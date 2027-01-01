use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc as std_mpsc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use agent_knights_core::{
    AcceptedGameAction, ActionRejection, GameActionPayload, GameOutcome, PendingGameAction, PriorityPromptPolicy, SeatId,
    SimulatorRevision,
};
use ironsmith::{
    CombatState, ExecutionProgress, GameResult, ObjectId, PlayerId, TriggerQueue, Zone,
    engine::prelude::{GameState, execute_turn_with},
};
use tokio::sync::mpsc;

use crate::{
    catalog::CardCatalog,
    deck::EngineSetup,
    error::{EngineError, InvalidSetupReason, MtgError, MtgResult},
    event::RawGameEvent,
    state::{EngineSnapshot, snapshot},
};

mod bridge;
mod fake;
mod validation;

use bridge::{IronsmithDecisionBridge, PregameDecision};
pub use fake::{FakeEngineDriver, FakeEngineStep};

/// Bounded-menu proof search units per source. Enough to settle ordinary
/// unaffordable cards quickly without letting the payment search explode.
pub const BOUNDED_MENU_PROOF_BUDGET: usize = 128;
/// Starting hand size (CR 103.5); Agent Knights games are Commander, so the
/// London mulligan always starts from seven.
const OPENING_HAND_SIZE: usize = 7;
/// Proven-offers flag is a bitmask with one bit per player index; all bits are
/// set for revisions that require proven payment for every seat.
pub const PROVEN_OFFERS_ALL_PLAYERS: u64 = u64::MAX;

/// Ironsmith guards deep recursion with `stacker::maybe_grow` red zones of up to 32 MiB (8 MiB on every
/// `StaticAbility` clone). Below a red zone, each guarded call maps a fresh 16-64 MiB stack and unmaps it
/// again, and on the default 2 MiB thread that ate most of the engine's time (5.6x slower). The reservation
/// is virtual: pages are only committed as the stack actually gets used.
pub const ENGINE_STACK_SIZE: usize = 256 * 1024 * 1024;

pub fn configure_priority_analysis(revision: SimulatorRevision) {
    let profile = revision.profile();
    ironsmith::game_loop::set_priority_analysis_bounded(profile.bounded_menu);
    ironsmith::game_loop::set_priority_analysis_bounded_proof_budget(if profile.bounded_menu {
        BOUNDED_MENU_PROOF_BUDGET
    } else {
        0
    });
    ironsmith::game_loop::set_priority_analysis_proven_offers_only(if profile.proven_offers {
        PROVEN_OFFERS_ALL_PLAYERS
    } else {
        0
    });
}

const STOP_POLL_INTERVAL: Duration = Duration::from_millis(10);

fn recv_decision_submission(rx: &std_mpsc::Receiver<DecisionSubmission>, stop: &AtomicBool) -> Option<DecisionSubmission> {
    loop {
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        match rx.recv_timeout(STOP_POLL_INTERVAL) {
            Ok(submission) => return Some(submission),
            Err(std_mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std_mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
}

fn wait_for_commit_ack(ready: &std_mpsc::Receiver<()>, stop: &AtomicBool) {
    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        match ready.recv_timeout(STOP_POLL_INTERVAL) {
            Ok(()) | Err(std_mpsc::RecvTimeoutError::Disconnected) => return,
            Err(std_mpsc::RecvTimeoutError::Timeout) => continue,
        }
    }
}

pub use agent_knights_core::GameTerminal as EngineOutcome;

/// Result of engine-side validation for a submitted decision response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecisionVerdict {
    Accepted,
    Rejected(ActionRejection),
}

pub struct DecisionSubmission {
    pub action: AcceptedGameAction,
    pub verdict: std_mpsc::SyncSender<DecisionVerdict>,
    pub ready: std_mpsc::Receiver<()>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitDecisionError {
    EngineClosed,
}

/// A submitted decision waiting for the engine's verdict and commit ack.
///
/// Split out from `submit_with_commit` so async callers can do the engine
/// validation on a blocking thread, run an async commit, and then acknowledge.
pub struct PendingDecision {
    verdict: std_mpsc::Receiver<DecisionVerdict>,
    ready: std_mpsc::SyncSender<()>,
}

impl PendingDecision {
    /// Block until the engine returns its verdict. Intended to run inside a
    /// blocking task so the caller does not occupy an async worker thread.
    pub fn receive_verdict(&mut self) -> Result<DecisionVerdict, SubmitDecisionError> {
        self.verdict.recv().map_err(|_| SubmitDecisionError::EngineClosed)
    }

    /// Silence the engine's wait for the commit acknowledgment.
    pub fn acknowledge(self) { let _ = self.ready.send(()); }
}

#[derive(Clone)]
pub struct EngineDecisionResponder {
    pub sender: std_mpsc::Sender<DecisionSubmission>,
}

impl EngineDecisionResponder {
    /// Submit an action and return a handle to await the engine's verdict.
    pub fn begin(&self, action: AcceptedGameAction) -> Result<PendingDecision, SubmitDecisionError> {
        let (verdict_tx, verdict_rx) = std_mpsc::sync_channel(0);
        let (ready_tx, ready_rx) = std_mpsc::sync_channel(0);
        self.sender
            .send(DecisionSubmission {
                action,
                verdict: verdict_tx,
                ready: ready_rx,
            })
            .map_err(|_| SubmitDecisionError::EngineClosed)?;
        Ok(PendingDecision {
            verdict: verdict_rx,
            ready: ready_tx,
        })
    }

    /// Submit an action and block until the engine validates it.
    pub fn send(&self, action: AcceptedGameAction) -> Result<DecisionVerdict, SubmitDecisionError> {
        self.submit_with_commit(action, || {})
    }

    /// Submit an action, run `commit` only after the engine accepts it (while
    /// the engine waits for the commit acknowledgment), and return the verdict.
    pub fn submit_with_commit<F>(&self, action: AcceptedGameAction, commit: F) -> Result<DecisionVerdict, SubmitDecisionError>
    where
        F: FnOnce(),
    {
        let mut pending = self.begin(action)?;
        let verdict = pending.receive_verdict()?;
        if let DecisionVerdict::Accepted = verdict {
            commit();
            pending.acknowledge();
        }
        Ok(verdict)
    }
}

pub struct EngineDecisionRequest {
    pub action: PendingGameAction,
    pub snapshot: EngineSnapshot,
    pub responder: EngineDecisionResponder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayAction {
    pub seat: SeatId,
    pub payload: GameActionPayload,
    pub simulator_revision: SimulatorRevision,
    pub priority_prompt_policy: PriorityPromptPolicy,
}

pub enum EngineEvent {
    /// Events observed since the last decision, emitted while a turn is still
    /// running so public history does not lag behind live state.
    Events {
        events: Vec<RawGameEvent>,
    },
    ReplayProgress {
        replayed: usize,
        total: usize,
    },
    /// State snapshot at a replayed decision, emitted just before the recorded
    /// action at `index` is applied. Used to build game playback tracks without
    /// disturbing live games (which ignore this event).
    ReplaySnapshot {
        index: usize,
        snapshot: EngineSnapshot,
    },
    ReplayFailed {
        error: MtgError,
    },
    Decision(EngineDecisionRequest),
    TurnCompleted {
        turn: u32,
        events: Vec<RawGameEvent>,
    },
    Finished {
        outcome: EngineOutcome,
        snapshot: EngineSnapshot,
        events: Vec<RawGameEvent>,
    },
    Failed {
        error: String,
    },
}

pub struct EngineSession {
    events: mpsc::UnboundedReceiver<EngineEvent>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl EngineSession {
    pub async fn next_event(&mut self) -> Option<EngineEvent> { self.events.recv().await }

    pub fn stop(&self) { self.stop.store(true, Ordering::SeqCst); }

    pub fn stop_flag(&self) -> Arc<AtomicBool> { self.stop.clone() }

    pub fn shutdown(mut self) {
        self.stop();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for EngineSession {
    fn drop(&mut self) { self.stop(); }
}

pub trait EngineDriver: Send + Sync {
    fn spawn(&self, setup: EngineSetup) -> MtgResult<EngineSession>;

    fn spawn_replay(&self, setup: EngineSetup, actions: Vec<ReplayAction>) -> MtgResult<EngineSession>;
}

#[derive(Clone)]
pub struct IronsmithEngine {
    catalog: Arc<CardCatalog>,
}

impl IronsmithEngine {
    pub fn new(catalog: Arc<CardCatalog>) -> Self { Self { catalog } }

    fn spawn_with_replay(&self, setup: EngineSetup, replay: Option<Vec<ReplayAction>>) -> MtgResult<EngineSession> {
        if !setup.lazy_priority_seats.is_empty()
            && replay
                .as_ref()
                .is_some_and(|actions| actions.iter().any(|action| !action.simulator_revision.uses_auto_passes()))
        {
            return Err(MtgError::InvalidSetup(InvalidSetupReason::LazySeatsReplayRequireAutoPasses));
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let catalog = self.catalog.clone();
        let stop_thread = stop.clone();
        let join = thread::Builder::new()
            .name("agent-knights-engine".to_owned())
            .stack_size(ENGINE_STACK_SIZE)
            .spawn(move || run_ironsmith_engine(catalog, setup, tx, stop_thread, replay))
            .map_err(|error| MtgError::Engine(EngineError::SpawnThread(error)))?;
        Ok(EngineSession {
            events: rx,
            stop,
            join: Some(join),
        })
    }
}

impl EngineDriver for IronsmithEngine {
    fn spawn(&self, setup: EngineSetup) -> MtgResult<EngineSession> { self.spawn_with_replay(setup, None) }

    fn spawn_replay(&self, setup: EngineSetup, actions: Vec<ReplayAction>) -> MtgResult<EngineSession> {
        self.spawn_with_replay(setup, Some(actions))
    }
}

fn run_ironsmith_engine(
    catalog: Arc<CardCatalog>,
    setup: EngineSetup,
    tx: mpsc::UnboundedSender<EngineEvent>,
    stop: Arc<AtomicBool>,
    replay: Option<Vec<ReplayAction>>,
) {
    let mut game = match build_game_state(&catalog, &setup) {
        Ok(game) => game,
        Err(error) => {
            let _ = tx.send(EngineEvent::Failed {
                error: error.to_string(),
            });
            return;
        }
    };

    let mut bridge = IronsmithDecisionBridge::new(
        tx.clone(),
        stop.clone(),
        game.turn.turn_number,
        replay,
        setup.priority_prompt_policy,
    );
    #[cfg(feature = "ironsmith-menu-skip")]
    if !setup.lazy_priority_seats.is_empty() {
        let lazy_seats = setup.lazy_priority_seats.clone();
        let pass_memory = bridge.pass_memory.clone();
        // Ironsmith keeps the hook thread-local, so games on other engine threads never see it.
        ironsmith::game_loop::set_priority_menu_skip(Some(Box::new(move |game: &GameState, player: PlayerId| {
            let seat = SeatId::from_index(player.index());
            lazy_seats.contains(&seat) && pass_memory.borrow_mut().skip_lazy_priority(game, seat)
        })));
    }
    configure_priority_analysis(bridge.active_simulator_revision());
    let pregame_ran = bridge.uses_pregame_mulligan();
    if pregame_ran {
        // The initial deal comes from hidden hand cards too; drop its raw
        // zone-change/draw records before the coordinator publishes the
        // explicit public Mulligan/OpeningHandKept events.
        bridge.discard_pending_events(&game);
        run_pregame_mulligan(&mut game, &mut bridge, &setup);
        if stop.load(Ordering::SeqCst) {
            return;
        }
    }
    let mut combat = CombatState::default();
    let mut trigger_queue = TriggerQueue::new();
    let mut turns_played = 0u32;
    let max_turns = setup.max_turns.max(1);

    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        if turns_played >= max_turns {
            if bridge.is_replaying() && bridge.replay_remaining() > 0 {
                let _ = tx.send(EngineEvent::ReplayFailed {
                    error: MtgError::ReplayUnusedActions {
                        remaining: bridge.replay_remaining(),
                    },
                });
                return;
            }
            let events = if bridge.is_replaying() {
                Vec::new()
            } else {
                bridge.drain_events(&game)
            };
            let _ = tx.send(EngineEvent::Finished {
                outcome: EngineOutcome::Aborted {
                    error: format!("turn limit reached ({max_turns})"),
                },
                snapshot: snapshot(&game),
                events,
            });
            return;
        }

        turns_played += 1;
        let active_turn = game.turn.turn_number;
        // `next_turn` swaps in a fresh turn_history, so the cursor has to reset
        // per turn instead of relying on the new record list being shorter. On
        // the first turn the pregame coordinator already advanced it past the
        // hidden deal/mulligan records, which haven't been swapped away yet.
        bridge.start_turn(active_turn, turns_played > 1 || !pregame_ran);
        let result = execute_turn_with(&mut game, &mut combat, &mut trigger_queue, &mut bridge);
        let replaying = bridge.is_replaying();
        let events = if replaying { Vec::new() } else { bridge.drain_events(&game) };

        match result {
            Ok(ExecutionProgress::Complete(())) => {
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                if !replaying {
                    let _ = tx.send(EngineEvent::TurnCompleted {
                        turn: active_turn,
                        events,
                    });
                }
                game.next_turn();
            }
            Ok(ExecutionProgress::GameOver(game_result)) => {
                if bridge.is_replaying() && bridge.replay_remaining() > 0 {
                    let _ = tx.send(EngineEvent::ReplayFailed {
                        error: MtgError::ReplayUnusedActions {
                            remaining: bridge.replay_remaining(),
                        },
                    });
                    return;
                }
                let outcome = map_game_result(game_result);
                let _ = tx.send(EngineEvent::Finished {
                    outcome,
                    snapshot: snapshot(&game),
                    events,
                });
                return;
            }
            Ok(ExecutionProgress::Pending(prompt)) => {
                let _ = tx.send(EngineEvent::Failed {
                    error: format!("unexpected pending decision: {prompt:?}"),
                });
                return;
            }
            Err(error) => {
                let _ = tx.send(EngineEvent::Failed {
                    error: format!("engine error: {error}"),
                });
                return;
            }
        }
    }
}

fn engine_player(seat: SeatId) -> MtgResult<PlayerId> {
    let index = u8::try_from(seat.index())
        .map_err(|_| MtgError::InvalidSetup(InvalidSetupReason::SeatExceedsEnginePlayerRange(seat.index())))?;
    Ok(PlayerId::from_index(index))
}

fn build_game_state(catalog: &CardCatalog, setup: &EngineSetup) -> MtgResult<GameState> {
    let prepared_players: Vec<PlayerId> = setup
        .seats
        .iter()
        .map(|prepared| engine_player(prepared.seat))
        .collect::<MtgResult<_>>()?;
    let player_names: Vec<String> = setup.seats.iter().map(|seat| seat.player_name.clone()).collect();
    catalog.with_registry(|registry| {
        let mut game = GameState::new(player_names, 40);
        game.set_random_seed(setup.seed);
        game.set_commander_damage_loss_enabled(true);
        game.set_commander_damage_loss_threshold(21);

        for (prepared, player) in setup.seats.iter().zip(prepared_players.iter().copied()) {
            for entry in &prepared.deck.commander {
                let definition = registry
                    .get(&entry.name)
                    .ok_or_else(|| MtgError::UnknownCards(vec![entry.name.clone()]))?;
                for _ in 0..entry.count {
                    let object = game.create_object_from_catalog_definition(definition, registry, player, Zone::Command);
                    game.set_as_commander(object, player);
                }
            }
            for entry in &prepared.deck.mainboard {
                let definition = registry
                    .get(&entry.name)
                    .ok_or_else(|| MtgError::UnknownCards(vec![entry.name.clone()]))?;
                for _ in 0..entry.count {
                    game.create_object_from_catalog_definition(definition, registry, player, Zone::Library);
                }
            }
        }

        for player in prepared_players.iter().copied() {
            game.shuffle_player_library(player);
        }
        for player in prepared_players.iter().copied() {
            game.draw_cards(player, OPENING_HAND_SIZE);
        }
        Ok(game)
    })
}

/// London mulligan run before the turn loop: each seat in ascending seat order
/// decides keep/mulligan. A mulligan shuffles the hand into the library, draws a
/// fresh seven, and immediately bottoms `max(0, n - free)` cards before the next
/// declaration round (CR 103.5). The first mulligan is free only in a
/// multiplayer game (more than two players) or Brawl (CR 103.5c / 800.6); Agent
/// Knights games are Commander, so two-seat games count every mulligan. Every
/// step is a normal pending action through the bridge, so it is committed,
/// replayed, timed and seat-scoped like any other decision.
fn run_pregame_mulligan(game: &mut GameState, bridge: &mut IronsmithDecisionBridge, setup: &EngineSetup) {
    let free_mulligans: u32 = u32::from(setup.seats.len() > 2);
    let turn = game.turn.turn_number;
    let mut seats = setup
        .seats
        .iter()
        .filter_map(|prepared| engine_player(prepared.seat).ok().map(|player| (prepared.seat, player)))
        .collect::<Vec<_>>();
    seats.sort_by_key(|(seat, _)| seat.index());
    for (seat, player) in seats {
        let mut mulligans: u32 = 0;
        loop {
            let can_mulligan = mulligans.saturating_sub(free_mulligans) < OPENING_HAND_SIZE as u32
                && game.player(player).is_some_and(|seat| !seat.hand.is_empty());
            let Some(decision) = bridge.decide_mulligan(game, player, can_mulligan) else {
                return;
            };
            let name = game
                .player(player)
                .map(|seat| seat.name.clone())
                .unwrap_or_else(|| format!("Seat {}", seat.index() + 1));
            match decision {
                PregameDecision::Keep => {
                    let summary = if mulligans == 0 {
                        format!("{name} keeps their opening hand")
                    } else {
                        format!(
                            "{name} keeps their opening hand after {mulligans} mulligan{}",
                            if mulligans == 1 { "" } else { "s" }
                        )
                    };
                    bridge.push_pregame_event(RawGameEvent {
                        turn,
                        kind: "OpeningHandKept".to_owned(),
                        category: agent_knights_core::HistoryEventCategory::Other,
                        actor: Some(seat),
                        object: None,
                        source: None,
                        summary,
                        amount: Some(mulligans),
                        life: None,
                    });
                    break;
                }
                PregameDecision::Mulligan => {
                    mulligan_redraw(game, player);
                    bridge.discard_pending_events(game);
                    mulligans += 1;
                    let hand_size = game.player(player).map(|seat| seat.hand.len()).unwrap_or(0);
                    let to_bottom = (mulligans.saturating_sub(free_mulligans) as usize).min(hand_size);
                    let bottomed = if to_bottom > 0 {
                        let Some(chosen) = bridge.decide_cards_to_bottom(game, player, to_bottom) else {
                            return;
                        };
                        move_cards_to_library_bottom(game, &chosen);
                        bridge.discard_pending_events(game);
                        chosen.len()
                    } else {
                        0
                    };
                    let summary = if bottomed > 0 {
                        format!(
                            "{name} takes mulligan {mulligans} and puts {bottomed} card{} on the bottom of their library",
                            if bottomed == 1 { "" } else { "s" }
                        )
                    } else {
                        format!("{name} takes mulligan {mulligans}")
                    };
                    bridge.push_pregame_event(RawGameEvent {
                        turn,
                        kind: "Mulligan".to_owned(),
                        category: agent_knights_core::HistoryEventCategory::Other,
                        actor: Some(seat),
                        object: None,
                        source: None,
                        summary,
                        amount: Some(mulligans),
                        life: None,
                    });
                }
            }
        }
    }
}

fn mulligan_redraw(game: &mut GameState, player: PlayerId) {
    let hand = game.player(player).map(|seat| seat.hand.clone()).unwrap_or_default();
    for id in hand {
        let _ = game.move_object_by_effect(id, Zone::Library);
    }
    game.shuffle_player_library(player);
    game.draw_cards(player, OPENING_HAND_SIZE);
}

/// Put bottomed cards on the bottom of their owner's library in hand order.
/// CR 103.5 lets the owner arrange them; v1 uses the deterministic hand order
/// instead of adding a separate Order prompt.
fn move_cards_to_library_bottom(game: &mut GameState, cards: &[ObjectId]) {
    for card_id in cards.iter().copied() {
        let Some(owner) = game.object(card_id).map(|object| object.owner) else {
            continue;
        };
        let Some(new_id) = game.move_object_by_effect(card_id, Zone::Library) else {
            continue;
        };
        let _ = game.move_library_card_to_bottom(owner, new_id, "mulligan card put on bottom");
    }
}

fn map_game_result(result: GameResult) -> EngineOutcome {
    match result {
        GameResult::Winner(player) => EngineOutcome::Finished {
            outcome: GameOutcome::Winner {
                seat: SeatId::from_index(player.index()),
                reason: "last player remaining".to_owned(),
            },
        },
        GameResult::Remaining(players) if players.len() == 1 => EngineOutcome::Finished {
            outcome: GameOutcome::Winner {
                seat: SeatId::from_index(players[0].index()),
                reason: "last player remaining".to_owned(),
            },
        },
        GameResult::Remaining(players) => EngineOutcome::Finished {
            outcome: GameOutcome::Draw {
                reason: format!("multiple players remaining: {}", players.len()),
            },
        },
        GameResult::Draw => EngineOutcome::Finished {
            outcome: GameOutcome::Draw {
                reason: "draw".to_owned(),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use agent_knights_core::PassUntil;
    use ironsmith::{
        ObjectId,
        decision::DecisionMaker,
        decisions::context::{BlockersContext, BooleanContext, SelectObjectsContext, SelectableObject},
        game_state::{Phase, Step},
    };

    use super::{
        bridge::{
            auto_pass_expired, auto_pass_expired_with, should_skip_non_active_flags, should_skip_non_active_flags_skip_policy_v1,
        },
        *,
    };

    fn replay_bridge() -> IronsmithDecisionBridge {
        let (tx, _rx) = mpsc::unbounded_channel();
        let replay = vec![
            ReplayAction {
                seat: SeatId::from_index(0),
                payload: GameActionPayload::Boolean(true),
                simulator_revision: SimulatorRevision::LegacyV1,
                priority_prompt_policy: PriorityPromptPolicy::Legacy,
            },
            ReplayAction {
                seat: SeatId::from_index(0),
                payload: GameActionPayload::Boolean(true),
                simulator_revision: SimulatorRevision::SkipPolicyV1,
                priority_prompt_policy: PriorityPromptPolicy::SkipEmptyStackPasses,
            },
            ReplayAction {
                seat: SeatId::from_index(0),
                payload: GameActionPayload::Boolean(true),
                simulator_revision: SimulatorRevision::AutoResolveV1,
                priority_prompt_policy: PriorityPromptPolicy::SkipEmptyStackPasses,
            },
            ReplayAction {
                seat: SeatId::from_index(0),
                payload: GameActionPayload::Boolean(true),
                simulator_revision: SimulatorRevision::BoundedMenuV1,
                priority_prompt_policy: PriorityPromptPolicy::SkipEmptyStackPasses,
            },
            ReplayAction {
                seat: SeatId::from_index(0),
                payload: GameActionPayload::Boolean(true),
                simulator_revision: SimulatorRevision::QaFixesV1,
                priority_prompt_policy: PriorityPromptPolicy::SkipEmptyStackPasses,
            },
            ReplayAction {
                seat: SeatId::from_index(0),
                payload: GameActionPayload::Boolean(true),
                simulator_revision: SimulatorRevision::PacingV1,
                priority_prompt_policy: PriorityPromptPolicy::SkipEmptyStackPasses,
            },
        ];
        IronsmithDecisionBridge::new(
            tx,
            Arc::new(AtomicBool::new(false)),
            1,
            Some(replay),
            PriorityPromptPolicy::Legacy,
        )
    }

    #[test]
    fn replay_switches_behavior_profile_at_action_revision_boundaries() {
        let mut bridge = replay_bridge();
        assert_eq!(bridge.active_simulator_revision(), SimulatorRevision::LegacyV1);
        assert_eq!(bridge.active_priority_prompt_policy(), PriorityPromptPolicy::Legacy);
        assert!(!bridge.auto_resolves_single_answer());

        bridge.replay.pop_front();
        assert_eq!(bridge.active_simulator_revision(), SimulatorRevision::SkipPolicyV1);
        assert_eq!(
            bridge.active_priority_prompt_policy(),
            PriorityPromptPolicy::SkipEmptyStackPasses
        );
        assert!(!bridge.auto_resolves_single_answer());

        bridge.replay.pop_front();
        assert_eq!(bridge.active_simulator_revision(), SimulatorRevision::AutoResolveV1);
        assert!(bridge.auto_resolves_single_answer());

        bridge.replay.pop_front();
        assert_eq!(bridge.active_simulator_revision(), SimulatorRevision::BoundedMenuV1);
        assert!(bridge.auto_resolves_single_answer());
        assert!(!bridge.active_simulator_revision().uses_proven_offers());

        bridge.replay.pop_front();
        assert_eq!(bridge.active_simulator_revision(), SimulatorRevision::QaFixesV1);
        assert!(bridge.auto_resolves_single_answer());
        assert!(!bridge.active_simulator_revision().uses_proven_offers());

        bridge.replay.pop_front();
        assert_eq!(bridge.active_simulator_revision(), SimulatorRevision::PacingV1);
        assert!(bridge.active_simulator_revision().uses_proven_offers());
        assert!(bridge.auto_resolves_single_answer());

        bridge.replay.pop_front();
        assert_eq!(bridge.active_simulator_revision(), SimulatorRevision::CURRENT);
        assert_eq!(bridge.active_priority_prompt_policy(), PriorityPromptPolicy::Legacy);
        assert!(bridge.auto_resolves_single_answer());
    }

    #[test]
    fn priority_analysis_policy_follows_simulator_revision() {
        configure_priority_analysis(SimulatorRevision::BoundedMenuV1);
        assert!(ironsmith::game_loop::priority_analysis_bounded());
        assert_eq!(
            ironsmith::game_loop::priority_analysis_bounded_proof_budget(),
            BOUNDED_MENU_PROOF_BUDGET
        );
        assert_eq!(ironsmith::game_loop::priority_analysis_proven_offers_only(), 0);

        configure_priority_analysis(SimulatorRevision::PacingV1);
        assert!(ironsmith::game_loop::priority_analysis_bounded());
        assert_eq!(
            ironsmith::game_loop::priority_analysis_proven_offers_only(),
            PROVEN_OFFERS_ALL_PLAYERS
        );

        configure_priority_analysis(SimulatorRevision::AutoResolveV1);
        assert!(!ironsmith::game_loop::priority_analysis_bounded());
        assert_eq!(ironsmith::game_loop::priority_analysis_bounded_proof_budget(), 0);
        assert_eq!(ironsmith::game_loop::priority_analysis_proven_offers_only(), 0);

        configure_priority_analysis(SimulatorRevision::LegacyV1);
        assert!(!ironsmith::game_loop::priority_analysis_bounded());
    }

    #[test]
    fn legacy_skip_rules_leave_combat_and_ending_windows_alone() {
        assert!(should_skip_non_active_flags_skip_policy_v1(
            true,
            false,
            Phase::FirstMain,
            true,
            false
        ));
        assert!(should_skip_non_active_flags_skip_policy_v1(
            true,
            false,
            Phase::Beginning,
            true,
            false
        ));
        assert!(!should_skip_non_active_flags_skip_policy_v1(
            true,
            false,
            Phase::Combat,
            true,
            false
        ));
        assert!(!should_skip_non_active_flags_skip_policy_v1(
            true,
            false,
            Phase::Ending,
            true,
            false
        ));
        assert!(!should_skip_non_active_flags_skip_policy_v1(
            false,
            false,
            Phase::FirstMain,
            true,
            false
        ));
        assert!(!should_skip_non_active_flags_skip_policy_v1(
            true,
            true,
            Phase::FirstMain,
            true,
            false
        ));
    }

    #[test]
    fn non_active_empty_stack_priority_is_skipped_except_key_windows() {
        assert!(should_skip_non_active_flags(true, false, Phase::FirstMain, None, true, false));
        assert!(should_skip_non_active_flags(true, false, Phase::NextMain, None, true, false));
        assert!(should_skip_non_active_flags(true, false, Phase::Beginning, None, true, false));
        assert!(!should_skip_non_active_flags(
            false,
            false,
            Phase::FirstMain,
            None,
            true,
            false
        ));
        assert!(!should_skip_non_active_flags(true, true, Phase::FirstMain, None, true, false));
        assert!(should_skip_non_active_flags(
            true,
            false,
            Phase::Combat,
            Some(Step::BeginCombat),
            true,
            false
        ));
        assert!(!should_skip_non_active_flags(
            true,
            false,
            Phase::Combat,
            Some(Step::DeclareBlockers),
            true,
            false
        ));
        assert!(should_skip_non_active_flags(
            true,
            false,
            Phase::Ending,
            Some(Step::Cleanup),
            true,
            false
        ));
        assert!(!should_skip_non_active_flags(
            true,
            false,
            Phase::Ending,
            Some(Step::End),
            true,
            false
        ));
        assert!(!should_skip_non_active_flags(
            true,
            false,
            Phase::FirstMain,
            None,
            false,
            false
        ));
        assert!(!should_skip_non_active_flags(true, false, Phase::Beginning, None, true, true));
    }

    #[test]
    fn auto_pass_expires_on_window_or_stack_changes() {
        let empty: Vec<(u64, Option<u64>)> = Vec::new();
        let stack = vec![(1u64, None)];
        assert!(!auto_pass_expired(
            PassUntil::PhaseEnd,
            1,
            Phase::Combat,
            &empty,
            1,
            Phase::Combat,
            &empty
        ));
        assert!(auto_pass_expired(
            PassUntil::PhaseEnd,
            1,
            Phase::Combat,
            &empty,
            1,
            Phase::NextMain,
            &empty
        ));
        assert!(auto_pass_expired(
            PassUntil::PhaseEnd,
            1,
            Phase::Combat,
            &empty,
            2,
            Phase::Combat,
            &empty
        ));
        assert!(auto_pass_expired(
            PassUntil::PhaseEnd,
            1,
            Phase::Combat,
            &empty,
            1,
            Phase::Combat,
            &stack
        ));
        assert!(!auto_pass_expired(
            PassUntil::TurnEnd,
            1,
            Phase::FirstMain,
            &empty,
            1,
            Phase::Combat,
            &empty
        ));
        assert!(auto_pass_expired(
            PassUntil::TurnEnd,
            1,
            Phase::FirstMain,
            &empty,
            1,
            Phase::Ending,
            &empty
        ));
        assert!(!auto_pass_expired(
            PassUntil::TurnEnd,
            1,
            Phase::Ending,
            &empty,
            1,
            Phase::Ending,
            &empty
        ));
        assert!(auto_pass_expired(
            PassUntil::NextStackChange,
            1,
            Phase::FirstMain,
            &empty,
            1,
            Phase::Ending,
            &stack
        ));
        assert!(!auto_pass_expired(
            PassUntil::NextStackChange,
            1,
            Phase::FirstMain,
            &empty,
            1,
            Phase::Ending,
            &empty
        ));
        assert!(
            auto_pass_expired_with(
                PassUntil::NextStackChange,
                1,
                Phase::FirstMain,
                &stack,
                1,
                Phase::Ending,
                &empty,
                true
            ) == false
        );
        let bigger = vec![(1u64, None), (2u64, None)];
        assert!(auto_pass_expired_with(
            PassUntil::NextStackChange,
            1,
            Phase::FirstMain,
            &stack,
            1,
            Phase::Ending,
            &bigger,
            true
        ));
    }

    #[test]
    fn qa_fixes_never_prompt_an_eliminated_seat() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut bridge = IronsmithDecisionBridge::new(
            tx,
            Arc::new(AtomicBool::new(false)),
            1,
            None,
            PriorityPromptPolicy::SkipEmptyStackPasses,
        );
        let mut game = GameState::new(vec!["Alice".to_owned(), "Bob".to_owned()], 40);
        let seat = PlayerId::from_index(0);
        game.mark_player_lost(seat).unwrap();

        let boolean = BooleanContext::new(seat, None, "May draw a card?");
        assert!(!bridge.decide_boolean(&game, &boolean));
        let objects = SelectObjectsContext::new(
            seat,
            None,
            "Discard a card",
            vec![SelectableObject::new(ObjectId::from_raw(7), "Forest")],
            1,
            Some(1),
        );
        assert!(bridge.decide_objects(&game, &objects).is_empty());
        assert!(rx.try_recv().is_err(), "eliminated seat must not receive pending decisions");
    }

    #[test]
    fn legacy_blockers_do_not_auto_resolve_when_blocks_are_offered() {
        use ironsmith::decisions::context::BlockerOptionContext;

        let (tx, _rx) = mpsc::unbounded_channel();
        let replay = vec![ReplayAction {
            seat: SeatId::from_index(1),
            payload: GameActionPayload::Blockers(Vec::new()),
            simulator_revision: SimulatorRevision::LegacyV1,
            priority_prompt_policy: PriorityPromptPolicy::Legacy,
        }];
        let mut bridge = IronsmithDecisionBridge::new(
            tx,
            Arc::new(AtomicBool::new(false)),
            1,
            Some(replay),
            PriorityPromptPolicy::Legacy,
        );
        let game = GameState::new(vec!["Alice".to_owned(), "Bob".to_owned()], 40);
        let blockers = BlockersContext::new(
            PlayerId::from_index(1),
            vec![BlockerOptionContext {
                attacker: ObjectId::from_raw(1),
                attacker_name: "Bear".to_owned(),
                valid_blockers: Vec::new(),
                min_blockers: 0,
            }],
        );
        assert!(bridge.decide_blockers(&game, &blockers).is_empty());
        assert!(bridge.replay.is_empty(), "legacy blockers must consume the recorded decision");
    }

    #[test]
    fn qa_fixes_emit_auto_resolved_blocker_note() {
        use ironsmith::decision::DecisionMaker;

        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut bridge = IronsmithDecisionBridge::new(
            tx,
            Arc::new(AtomicBool::new(false)),
            1,
            None,
            PriorityPromptPolicy::SkipEmptyStackPasses,
        );
        let game = GameState::new(vec!["Alice".to_owned(), "Bob".to_owned()], 40);
        let blockers = BlockersContext::new(PlayerId::from_index(1), Vec::new());
        assert!(bridge.decide_blockers(&game, &blockers).is_empty());
        match rx.try_recv().unwrap() {
            EngineEvent::Events { events } => {
                assert_eq!(events.len(), 1);
                assert_eq!(events[0].kind, "DeclareBlockersAutoResolved");
                assert!(events[0].summary.contains("no legal blocks"));
            }
            _ => panic!("expected synthetic auto-resolved blockers event"),
        }
    }

    #[test]
    fn qa_fixes_reuse_one_answer_for_repeated_optional_triggers() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let replay = vec![ReplayAction {
            seat: SeatId::from_index(0),
            payload: GameActionPayload::Boolean(true),
            simulator_revision: SimulatorRevision::QaFixesV1,
            priority_prompt_policy: PriorityPromptPolicy::SkipEmptyStackPasses,
        }];
        let mut bridge =
            IronsmithDecisionBridge::new(tx, stop.clone(), 1, Some(replay), PriorityPromptPolicy::SkipEmptyStackPasses);
        let game = GameState::new(vec!["Alice".to_owned(), "Bob".to_owned()], 40);
        let player = PlayerId::from_index(0);
        let context = BooleanContext::new(player, Some(ObjectId::from_raw(42)), "May become a Dragon?");

        assert!(bridge.decide_boolean(&game, &context));
        stop.store(true, Ordering::SeqCst);
        assert!(
            bridge.decide_boolean(&game, &context),
            "second identical optional trigger should reuse the first answer"
        );
        let other = BooleanContext::new(player, Some(ObjectId::from_raw(43)), "May become a Dragon?");
        assert!(
            !bridge.decide_boolean(&game, &other),
            "a different source must not reuse the cached answer"
        );
    }
}
