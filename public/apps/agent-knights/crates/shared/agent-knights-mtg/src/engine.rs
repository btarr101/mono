use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc as std_mpsc,
    },
    thread::{self, JoinHandle},
};

use agent_knights_core::{
    AcceptedGameAction, ActionRejection, GameActionChoices, GameActionId, GameActionPayload, GameObjectId, GameOutcome,
    InvalidAttackersReason, PassUntil, PendingGameAction, PriorityActionView, PriorityPromptPolicy, SeatId, SimulatorRevision,
};
use ironsmith::{
    CombatError, CombatState, ExecutionProgress, GameLoopError, GameResult, ObjectId, PlayerId, ResponseError, TriggerQueue,
    Zone, apply_attacker_declarations, apply_blocker_declarations,
    color::Color as IronsmithColor,
    decision::LegalAction,
    decisions::{
        ProliferateResponse,
        context::{
            AttackersContext, BlockersContext, BooleanContext, ColorsContext, CountersContext, DistributeContext,
            ManaPaymentContext, NumberContext, OrderContext, PartitionContext, PriorityContext, ProliferateContext,
            SelectObjectsContext, SelectOptionsContext, TargetsContext, TextInputContext,
        },
        spec::{AttackerDeclaration, BlockerDeclaration},
    },
    engine::prelude::{GameState, execute_turn_with},
    game_state::{Phase, Step, Target},
    mana_payment::ManaPaymentResponse,
    object::CounterType,
};
use tokio::sync::mpsc;

use crate::{
    catalog::CardCatalog,
    decision::{
        EngineReply, ReplyContext, auto_attackers_choice, auto_blockers_choice, auto_boolean_choice, auto_color_choice,
        auto_counters_choice, auto_distribution_choice, auto_mana_payment_response, auto_number_choice, auto_objects_choice,
        auto_options_choice, auto_order_choice, auto_partition_choice, auto_proliferate_choice, auto_targets_choice,
        auto_text_choice, choices_attackers, choices_blockers, choices_boolean, choices_colors, choices_counters,
        choices_distribution, choices_mana_payment, choices_number, choices_objects, choices_options, choices_order,
        choices_partition, choices_priority, choices_proliferate, choices_targets, choices_text, filter_live_object_candidates,
        is_unambiguous_mana_plan, to_engine_reply,
    },
    deck::EngineSetup,
    error::{MtgError, MtgResult},
    event::{RawGameEvent, extract_new_events},
    state::{EngineSnapshot, snapshot},
};

/// Bounded-menu proof search units per source. Enough to settle ordinary
/// unaffordable cards quickly without letting the payment search explode.
const BOUNDED_MENU_PROOF_BUDGET: usize = 128;
/// Proven-offers flag is a bitmask with one bit per player index; all bits are
/// set for revisions that require proven payment for every seat.
const PROVEN_OFFERS_ALL_PLAYERS: u64 = u64::MAX;

fn configure_priority_analysis(revision: SimulatorRevision) {
    let bounded = revision.uses_bounded_menu();
    ironsmith::game_loop::set_priority_analysis_bounded(bounded);
    ironsmith::game_loop::set_priority_analysis_bounded_proof_budget(if bounded { BOUNDED_MENU_PROOF_BUDGET } else { 0 });
    ironsmith::game_loop::set_priority_analysis_proven_offers_only(if revision.uses_proven_offers() {
        PROVEN_OFFERS_ALL_PLAYERS
    } else {
        0
    });
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineOutcome {
    pub outcome: Option<GameOutcome>,
    pub error: Option<String>,
}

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
    sender: mpsc::UnboundedSender<DecisionSubmission>,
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
        if matches!(verdict, DecisionVerdict::Accepted) {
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

/// Ironsmith guards deep recursion with `stacker::maybe_grow` red zones of up to 32 MiB (8 MiB on every
/// `StaticAbility` clone). Below a red zone, each guarded call maps a fresh 16-64 MiB stack and unmaps it
/// again, and on the default 2 MiB thread that ate most of the engine's time (5.6x slower). The reservation
/// is virtual: pages are only committed as the stack actually gets used.
pub const ENGINE_STACK_SIZE: usize = 256 * 1024 * 1024;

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
            return Err(MtgError::InvalidSetup(
                "lazy priority seats require replay actions on a simulator revision with auto passes".to_owned(),
            ));
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let catalog = self.catalog.clone();
        let stop_thread = stop.clone();
        let join = thread::Builder::new()
            .name("agent-knights-engine".to_owned())
            .stack_size(ENGINE_STACK_SIZE)
            .spawn(move || run_ironsmith_engine(catalog, setup, tx, stop_thread, replay))
            .map_err(|error| MtgError::Engine(format!("spawn engine thread: {error}")))?;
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeEngineStep {
    Events {
        events: Vec<RawGameEvent>,
    },
    Decision {
        action: PendingGameAction,
        snapshot: Option<EngineSnapshot>,
    },
    DecisionRejectedOnce {
        action: PendingGameAction,
        snapshot: Option<EngineSnapshot>,
        rejection: ActionRejection,
    },
    TurnCompleted {
        turn: u32,
        events: Vec<RawGameEvent>,
    },
    Finish {
        outcome: EngineOutcome,
        snapshot: Option<EngineSnapshot>,
        events: Vec<RawGameEvent>,
    },
}

#[derive(Clone)]
pub struct FakeEngineDriver {
    steps: Arc<Vec<FakeEngineStep>>,
    replies: Arc<Mutex<Vec<GameActionPayload>>>,
}

impl FakeEngineDriver {
    pub fn new(steps: Vec<FakeEngineStep>) -> Self {
        Self {
            steps: Arc::new(steps),
            replies: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn replies(&self) -> Vec<GameActionPayload> { self.replies.lock().map(|replies| replies.clone()).unwrap_or_default() }
}

impl FakeEngineDriver {
    fn spawn_with_replay(&self, replay: Option<Vec<ReplayAction>>) -> MtgResult<EngineSession> {
        let (tx, rx) = mpsc::unbounded_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let steps = self.steps.clone();
        let replies = self.replies.clone();
        let stop_thread = stop.clone();
        let join = thread::Builder::new()
            .name("agent-knights-fake-engine".to_owned())
            .spawn(move || run_fake_engine(steps, replies, tx, stop_thread, replay))
            .map_err(|error| MtgError::Engine(format!("spawn fake engine thread: {error}")))?;
        Ok(EngineSession {
            events: rx,
            stop,
            join: Some(join),
        })
    }
}

impl EngineDriver for FakeEngineDriver {
    fn spawn(&self, _setup: EngineSetup) -> MtgResult<EngineSession> { self.spawn_with_replay(None) }

    fn spawn_replay(&self, _setup: EngineSetup, actions: Vec<ReplayAction>) -> MtgResult<EngineSession> {
        self.spawn_with_replay(Some(actions))
    }
}

fn run_fake_engine(
    steps: Arc<Vec<FakeEngineStep>>,
    replies: Arc<Mutex<Vec<GameActionPayload>>>,
    tx: mpsc::UnboundedSender<EngineEvent>,
    stop: Arc<AtomicBool>,
    replay: Option<Vec<ReplayAction>>,
) {
    // An empty replay log still means "rebuilding persisted state": suppress
    // events until the first live decision so history is not appended twice.
    let replay_total = replay.as_ref().map_or(0, Vec::len);
    let mut replaying = replay.is_some();
    let mut replay = std::collections::VecDeque::from(replay.unwrap_or_default());
    let mut consumed = 0usize;

    for step in steps.iter() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let mut reject_once = match step {
            FakeEngineStep::DecisionRejectedOnce { rejection, .. } => Some(rejection.clone()),
            _ => None,
        };
        match step.clone() {
            FakeEngineStep::Events { events } => {
                if !replaying && tx.send(EngineEvent::Events { events }).is_err() {
                    return;
                }
            }
            FakeEngineStep::Decision { action, snapshot } | FakeEngineStep::DecisionRejectedOnce { action, snapshot, .. } => {
                if replaying {
                    if let Some(recorded) = replay.pop_front() {
                        let index = consumed;
                        consumed += 1;
                        if recorded.seat != action.seat {
                            let _ = tx.send(EngineEvent::ReplayFailed {
                                error: MtgError::ReplayDivergence {
                                    index,
                                    reason: format!(
                                        "recorded seat {} does not match decision seat {}",
                                        recorded.seat, action.seat
                                    ),
                                },
                            });
                            return;
                        }
                        if let Err(error) = action.parse_submission(recorded.payload.clone()) {
                            let _ = tx.send(EngineEvent::ReplayFailed {
                                error: MtgError::ReplayDivergence {
                                    index,
                                    reason: error.to_string(),
                                },
                            });
                            return;
                        }
                        if let Ok(mut replies) = replies.lock() {
                            replies.push(recorded.payload);
                        }
                        let _ = tx.send(EngineEvent::ReplayProgress {
                            replayed: index + 1,
                            total: replay_total,
                        });
                        continue;
                    }
                    replaying = false;
                }

                let (submission_tx, mut submission_rx) = mpsc::unbounded_channel();
                let event = EngineEvent::Decision(EngineDecisionRequest {
                    action,
                    snapshot: snapshot.unwrap_or_default(),
                    responder: EngineDecisionResponder { sender: submission_tx },
                });
                if tx.send(event).is_err() {
                    return;
                }
                loop {
                    let Some(DecisionSubmission {
                        action: accepted,
                        verdict,
                        ready,
                    }) = submission_rx.blocking_recv()
                    else {
                        return;
                    };
                    if let Some(rejection) = reject_once.take() {
                        let _ = verdict.send(DecisionVerdict::Rejected(rejection));
                        continue;
                    }
                    if let Ok(mut replies) = replies.lock() {
                        replies.push(accepted.into_payload());
                    }
                    let _ = verdict.send(DecisionVerdict::Accepted);
                    let _ = ready.recv();
                    break;
                }
            }
            FakeEngineStep::TurnCompleted { turn, events } => {
                if !replaying && tx.send(EngineEvent::TurnCompleted { turn, events }).is_err() {
                    return;
                }
            }
            FakeEngineStep::Finish {
                outcome,
                snapshot,
                events,
            } => {
                if replaying && !replay.is_empty() {
                    let _ = tx.send(EngineEvent::ReplayFailed {
                        error: MtgError::ReplayUnusedActions { remaining: replay.len() },
                    });
                    return;
                }
                let _ = tx.send(EngineEvent::Finished {
                    outcome,
                    snapshot: snapshot.unwrap_or_default(),
                    events: if replaying { Vec::new() } else { events },
                });
                return;
            }
        }
    }
    if replaying && !replay.is_empty() {
        let _ = tx.send(EngineEvent::ReplayFailed {
            error: MtgError::ReplayUnusedActions { remaining: replay.len() },
        });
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
                outcome: EngineOutcome {
                    outcome: None,
                    error: Some(format!("turn limit reached ({max_turns})")),
                },
                snapshot: snapshot(&game),
                events,
            });
            return;
        }

        turns_played += 1;
        let active_turn = game.turn.turn_number;
        // `next_turn` swaps in a fresh turn_history, so the cursor has to reset
        // per turn instead of relying on the new record list being shorter.
        bridge.start_turn(active_turn);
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

fn filter_proven_priority_context(game: &GameState, ctx: &PriorityContext) -> Option<PriorityContext> {
    let proven = ctx.payment_proven_actions.as_ref()?;
    let actions: Vec<LegalAction> = ctx
        .actions
        .iter()
        .filter(|action| matches!(action, LegalAction::PassPriority) || proven.contains(action))
        .cloned()
        .collect();
    if actions.len() == ctx.actions.len() {
        return None;
    }
    let mut filtered = PriorityContext::new(game, ctx.player, actions).ok()?;
    filtered.analysis_complete = ctx.analysis_complete;
    filtered.payment_proven_actions = Some(proven.clone());
    filtered.presentation_actions = ctx.presentation_actions.clone();
    filtered.payment_unresolved = ctx.payment_unresolved;
    filtered.payment_unknown_actions = ctx.payment_unknown_actions.clone();
    Some(filtered)
}

fn should_skip_non_active_priority(game: &GameState, player: PlayerId, actions: &[PriorityActionView]) -> bool {
    let has_pass = actions.iter().any(|action| action.kind == "pass_priority");
    let has_pregame = actions.iter().any(|action| {
        matches!(
            action.kind.as_str(),
            "keep_opening_hand"
                | "take_mulligan"
                | "choose_pregame_teammate"
                | "continue_pregame"
                | "begin_game"
                | "use_pregame_action"
        )
    });
    should_skip_non_active_flags(
        game.stack.is_empty(),
        player == game.turn.active_player,
        game.turn.phase,
        game.turn.step,
        has_pass,
        has_pregame,
    )
}

fn should_skip_non_active_flags(
    stack_empty: bool,
    player_is_active: bool,
    phase: Phase,
    step: Option<Step>,
    has_pass: bool,
    has_pregame: bool,
) -> bool {
    if !stack_empty || player_is_active || !has_pass || has_pregame {
        return false;
    }
    match phase {
        Phase::Beginning | Phase::FirstMain | Phase::NextMain => true,
        // One response window in combat (blockers) and one last-chance window
        // at end step; the other empty-stack sub-steps just burn round trips.
        Phase::Combat => step != Some(Step::DeclareBlockers),
        Phase::Ending => step != Some(Step::End),
    }
}

fn should_skip_non_active_priority_skip_policy_v1(game: &GameState, player: PlayerId, actions: &[PriorityActionView]) -> bool {
    let has_pass = actions.iter().any(|action| action.kind == "pass_priority");
    let has_pregame = actions.iter().any(|action| {
        matches!(
            action.kind.as_str(),
            "keep_opening_hand"
                | "take_mulligan"
                | "choose_pregame_teammate"
                | "continue_pregame"
                | "begin_game"
                | "use_pregame_action"
        )
    });
    should_skip_non_active_flags_skip_policy_v1(
        game.stack.is_empty(),
        player == game.turn.active_player,
        game.turn.phase,
        has_pass,
        has_pregame,
    )
}

fn should_skip_non_active_flags_skip_policy_v1(
    stack_empty: bool,
    player_is_active: bool,
    phase: Phase,
    has_pass: bool,
    has_pregame: bool,
) -> bool {
    stack_empty && !player_is_active && !matches!(phase, Phase::Combat | Phase::Ending) && has_pass && !has_pregame
}

fn priority_pass_signature(
    revision: SimulatorRevision,
    game: &GameState,
    actions: &[PriorityActionView],
) -> PriorityPassSignature {
    match revision {
        SimulatorRevision::SkipPolicyV1 => PriorityPassSignature::SkipPolicyV1 {
            active_player: SeatId::from_index(game.turn.active_player.index()),
            turn_number: game.turn.turn_number,
            phase: game.turn.phase,
            actions: actions
                .iter()
                .map(|action| (action.kind.clone(), action.label.clone()))
                .collect(),
        },
        SimulatorRevision::LegacyV1
        | SimulatorRevision::AutoResolveV1
        | SimulatorRevision::BoundedMenuV1
        | SimulatorRevision::QaFixesV1
        | SimulatorRevision::PacingV1 => PriorityPassSignature::AutoResolveV1 {
            active_player: SeatId::from_index(game.turn.active_player.index()),
            turn_number: game.turn.turn_number,
            stack_empty: game.stack.is_empty(),
            actions: actions
                .iter()
                .filter(|action| action.kind != "pass_priority" && action.kind != "activate_mana_ability")
                .map(|action| (action.kind.clone(), action.label.clone()))
                .collect(),
        },
    }
}

fn stack_fingerprint(game: &GameState) -> Vec<(u64, Option<u64>)> {
    game.stack
        .iter()
        .map(|entry| (entry.object_id.0, entry.ability_id.map(|id| id.0)))
        .collect()
}

fn auto_pass_expired(
    until: PassUntil,
    saved_turn: u32,
    saved_phase: Phase,
    saved_stack: &[(u64, Option<u64>)],
    turn: u32,
    phase: Phase,
    stack: &[(u64, Option<u64>)],
) -> bool {
    auto_pass_expired_with(until, saved_turn, saved_phase, saved_stack, turn, phase, stack, false)
}

fn auto_pass_expired_with(
    until: PassUntil,
    saved_turn: u32,
    saved_phase: Phase,
    saved_stack: &[(u64, Option<u64>)],
    turn: u32,
    phase: Phase,
    stack: &[(u64, Option<u64>)],
    next_stack_change_waits_for_new_object: bool,
) -> bool {
    if turn != saved_turn {
        return true;
    }
    match until {
        PassUntil::PhaseEnd => stack != saved_stack || phase != saved_phase,
        PassUntil::TurnEnd => stack != saved_stack || (saved_phase != Phase::Ending && phase == Phase::Ending),
        PassUntil::NextStackChange => {
            if next_stack_change_waits_for_new_object {
                stack.iter().any(|entry| !saved_stack.contains(entry))
            } else {
                stack != saved_stack
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DecisionValidation {
    None,
    Attackers,
    Blockers,
}

fn validate_reply(
    game: &GameState,
    player: PlayerId,
    validation: DecisionValidation,
    reply: &EngineReply,
) -> Result<(), ActionRejection> {
    match (validation, reply) {
        (DecisionValidation::Attackers, EngineReply::Attackers(declarations)) => {
            validate_attacker_declarations(game, declarations)
        }
        (DecisionValidation::Blockers, EngineReply::Blockers(declarations)) => {
            validate_blocker_declarations(game, player, declarations)
        }
        (DecisionValidation::None, _) | (DecisionValidation::Attackers | DecisionValidation::Blockers, _) => Ok(()),
    }
}

fn validate_attacker_declarations(game: &GameState, declarations: &[AttackerDeclaration]) -> Result<(), ActionRejection> {
    let mut trial_game = game.clone();
    let mut trial_combat = game.combat.clone().unwrap_or_default();
    let mut trial_triggers = TriggerQueue::new();
    let declarations: Vec<ironsmith::AttackerDeclaration> = declarations
        .iter()
        .map(|declaration| ironsmith::AttackerDeclaration {
            creature: declaration.creature,
            target: declaration.target.clone(),
        })
        .collect();
    match apply_attacker_declarations(&mut trial_game, &mut trial_combat, &mut trial_triggers, &declarations) {
        Ok(()) => Ok(()),
        Err(error) => match rejection_from_game_loop(error, false) {
            Some(rejection) => Err(rejection),
            None => Ok(()),
        },
    }
}

fn validate_blocker_declarations(
    game: &GameState,
    player: PlayerId,
    declarations: &[BlockerDeclaration],
) -> Result<(), ActionRejection> {
    let mut trial_game = game.clone();
    let mut trial_combat = game.combat.clone().unwrap_or_default();
    let mut trial_triggers = TriggerQueue::new();
    let declarations: Vec<ironsmith::BlockerDeclaration> = declarations
        .iter()
        .map(|declaration| ironsmith::BlockerDeclaration {
            blocker: declaration.blocker,
            blocking: declaration.blocking,
        })
        .collect();
    match apply_blocker_declarations(&mut trial_game, &mut trial_combat, &mut trial_triggers, &declarations, player) {
        Ok(()) => Ok(()),
        Err(error) => match rejection_from_game_loop(error, true) {
            Some(rejection) => Err(rejection),
            None => Ok(()),
        },
    }
}

fn rejection_from_game_loop(error: GameLoopError, blockers: bool) -> Option<ActionRejection> {
    match error {
        GameLoopError::ResponseError(response) => Some(match response {
            ResponseError::InvalidAttackers(message) => ActionRejection::from_attackers_message(message),
            ResponseError::InvalidBlockers(message) => ActionRejection::InvalidBlockers { message },
            ResponseError::InvalidTargets(message) => ActionRejection::InvalidTargets { message },
            ResponseError::IllegalChoice(message) => ActionRejection::IllegalChoice { message },
            ResponseError::WrongResponseType => ActionRejection::WrongResponseType,
            ResponseError::NoDecisionPending => ActionRejection::NoDecisionPending,
        }),
        GameLoopError::CombatError(combat) if blockers => Some(ActionRejection::InvalidBlockers {
            message: combat.to_string(),
        }),
        GameLoopError::CombatError(combat) => Some(match combat {
            CombatError::MustAttackNotDeclared(creature) => ActionRejection::InvalidAttackers {
                reason: InvalidAttackersReason::MustAttackNotDeclared {
                    creature: GameObjectId::from_raw(creature.0),
                },
            },
            other => ActionRejection::InvalidAttackers {
                reason: InvalidAttackersReason::Other {
                    message: other.to_string(),
                },
            },
        }),
        _ => None,
    }
}

fn trace_priority_prompt(seat: SeatId, game: &GameState, actions: &[PriorityActionView]) {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("AGENT_KNIGHTS_TRACE_PRIORITY").is_some()) {
        return;
    }
    let kinds: Vec<&str> = actions.iter().map(|action| action.kind.as_str()).collect();
    eprintln!(
        "priority prompt: seat={} turn={} phase={} step={:?} stack={} actions={kinds:?}",
        seat.index(),
        game.turn.turn_number,
        game.turn.phase,
        game.turn.step,
        game.stack.len()
    );
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AutoPassState {
    until: PassUntil,
    turn_number: u32,
    phase: Phase,
    stack: Vec<(u64, Option<u64>)>,
}

impl AutoPassState {
    fn capture(until: PassUntil, game: &GameState) -> Self {
        Self {
            until,
            turn_number: game.turn.turn_number,
            phase: game.turn.phase,
            stack: stack_fingerprint(game),
        }
    }

    fn is_expired(&self, game: &GameState, next_stack_change_waits_for_new_object: bool) -> bool {
        let stack = stack_fingerprint(game);
        if next_stack_change_waits_for_new_object {
            auto_pass_expired_with(
                self.until,
                self.turn_number,
                self.phase,
                &self.stack,
                game.turn.turn_number,
                game.turn.phase,
                &stack,
                true,
            )
        } else {
            auto_pass_expired(
                self.until,
                self.turn_number,
                self.phase,
                &self.stack,
                game.turn.turn_number,
                game.turn.phase,
                &stack,
            )
        }
    }
}

/// What the bridge remembers about priority passes during a turn. The lazy-priority hook shares it, so a
/// pass the engine makes on a seat's behalf lands in the same memory the bridge reads.
#[derive(Default)]
struct PriorityPassMemory {
    last_passes: HashMap<SeatId, PriorityPassSignature>,
    auto_passes: HashMap<SeatId, AutoPassState>,
}

impl PriorityPassMemory {
    fn clear(&mut self) {
        self.last_passes.clear();
        self.auto_passes.clear();
    }

    /// Whether the engine may pass for a lazy-priority seat without building its menu
    /// (`GameSetup::lazy_priority_seats`). Such a seat passes everywhere except its own main phase with
    /// an empty stack and windows where another player controls the top of the stack, but only the
    /// windows where skipping the bridge can't change what it would remember are skipped:
    /// - another player's turn with an empty stack: a pass remembered there only collapses later
    ///   empty-stack prompts in the same turn, and this seat passes those too;
    /// - the seat's own object on top of the stack: the bridge would forget the seat's last empty-stack
    ///   pass, so that happens here instead.
    /// The active player's empty-stack windows always go to the bridge, because a pass there is
    /// remembered and can collapse that player's next identical prompt.
    #[cfg(any(feature = "ironsmith-menu-skip", test))]
    fn skip_lazy_priority_for(&mut self, top_controller: Option<SeatId>, active_player: SeatId, seat: SeatId) -> bool {
        // A seat with a `pass_until` in force is the bridge's to answer, including expiring it.
        if self.auto_passes.contains_key(&seat) {
            return false;
        }
        match top_controller {
            Some(controller) if controller == seat => {
                // Lazy seats are validated to run on auto-pass revisions, where the bridge forgets this.
                self.last_passes.remove(&seat);
                true
            }
            Some(_) => false,
            None => active_player != seat,
        }
    }

    #[cfg(feature = "ironsmith-menu-skip")]
    fn skip_lazy_priority(&mut self, game: &GameState, seat: SeatId) -> bool {
        self.skip_lazy_priority_for(
            game.stack.last().map(|top| SeatId::from_index(top.controller.index())),
            SeatId::from_index(game.turn.active_player.index()),
            seat,
        )
    }
}

fn build_game_state(catalog: &CardCatalog, setup: &EngineSetup) -> MtgResult<GameState> {
    let player_names: Vec<String> = setup.seats.iter().map(|seat| seat.player_name.clone()).collect();
    catalog.with_registry(|registry| {
        let mut game = GameState::new(player_names, 40);
        game.set_random_seed(setup.seed);
        game.set_commander_damage_loss_enabled(true);
        game.set_commander_damage_loss_threshold(21);

        for prepared in &setup.seats {
            let player = PlayerId::from_index(prepared.seat.index() as u8);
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

        for prepared in &setup.seats {
            let player = PlayerId::from_index(prepared.seat.index() as u8);
            game.shuffle_player_library(player);
        }
        for prepared in &setup.seats {
            let player = PlayerId::from_index(prepared.seat.index() as u8);
            game.draw_cards(player, 7);
        }
        Ok(game)
    })
}

fn map_game_result(result: GameResult) -> EngineOutcome {
    match result {
        GameResult::Winner(player) => EngineOutcome {
            outcome: Some(GameOutcome::Winner {
                seat: SeatId::from_index(player.index()),
                reason: "last player remaining".to_owned(),
            }),
            error: None,
        },
        GameResult::Remaining(players) if players.len() == 1 => EngineOutcome {
            outcome: Some(GameOutcome::Winner {
                seat: SeatId::from_index(players[0].index()),
                reason: "last player remaining".to_owned(),
            }),
            error: None,
        },
        GameResult::Remaining(players) => EngineOutcome {
            outcome: Some(GameOutcome::Draw {
                reason: format!("multiple players remaining: {}", players.len()),
            }),
            error: None,
        },
        GameResult::Draw => EngineOutcome {
            outcome: Some(GameOutcome::Draw {
                reason: "draw".to_owned(),
            }),
            error: None,
        },
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PriorityPassSignature {
    SkipPolicyV1 {
        active_player: SeatId,
        turn_number: u32,
        phase: Phase,
        actions: Vec<(String, String)>,
    },
    AutoResolveV1 {
        active_player: SeatId,
        turn_number: u32,
        stack_empty: bool,
        actions: Vec<(String, String)>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OptionalTriggerKey {
    turn: u32,
    phase: Phase,
    step: Option<Step>,
    seat: SeatId,
    source: Option<u64>,
    description: String,
    can_accept: bool,
}

fn player_in_game(game: &GameState, player: PlayerId) -> bool { game.player(player).is_some_and(|player| player.is_in_game()) }

fn optional_trigger_key(game: &GameState, ctx: &BooleanContext) -> Option<OptionalTriggerKey> {
    let source = ctx.source?;
    if ctx.friend_candidate.is_some() || ctx.revealed_piles.is_some() || ctx.private_acceptance || !ctx.can_accept {
        return None;
    }
    Some(OptionalTriggerKey {
        turn: game.turn.turn_number,
        phase: game.turn.phase,
        step: game.turn.step,
        seat: SeatId::from_index(ctx.player.index()),
        source: Some(source.0),
        description: ctx.description.clone(),
        can_accept: ctx.can_accept,
    })
}

fn should_skip_trigger_batch_priority(game: &GameState, player: PlayerId, actions: &[PriorityActionView]) -> bool {
    let has_pass = actions.iter().any(|action| action.kind == "pass_priority");
    has_pass
        && player != game.turn.active_player
        && game.stack.len() > 1
        && game
            .stack
            .iter()
            .all(|entry| entry.is_ability && entry.controller == game.turn.active_player)
}

struct IronsmithDecisionBridge {
    tx: mpsc::UnboundedSender<EngineEvent>,
    stop: Arc<AtomicBool>,
    event_cursor: usize,
    current_turn: u32,
    replay: std::collections::VecDeque<ReplayAction>,
    replay_total: usize,
    replaying: bool,
    priority_policy: PriorityPromptPolicy,
    pass_memory: Rc<RefCell<PriorityPassMemory>>,
    optional_trigger_answer: Option<(OptionalTriggerKey, bool)>,
}

impl IronsmithDecisionBridge {
    fn new(
        tx: mpsc::UnboundedSender<EngineEvent>,
        stop: Arc<AtomicBool>,
        current_turn: u32,
        replay: Option<Vec<ReplayAction>>,
        priority_policy: PriorityPromptPolicy,
    ) -> Self {
        let replaying = replay.is_some();
        let replay = std::collections::VecDeque::from(replay.unwrap_or_default());
        let replay_total = replay.len();
        Self {
            tx,
            stop,
            event_cursor: 0,
            current_turn,
            replaying,
            replay,
            replay_total,
            priority_policy,
            pass_memory: Rc::default(),
            optional_trigger_answer: None,
        }
    }

    fn is_replaying(&self) -> bool { self.replaying }

    fn qa_fixes_enabled(&self) -> bool { self.active_simulator_revision().uses_qa_fixes() }

    fn push_event(&mut self, event: RawGameEvent) {
        if self.is_replaying() {
            return;
        }
        if self.tx.send(EngineEvent::Events { events: vec![event] }).is_err() {
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    fn replay_remaining(&self) -> usize { self.replay.len() }

    /// Behavior revision for the decision currently being produced: the next
    /// recorded action's revision while replaying, current bridge revision live.
    fn active_simulator_revision(&self) -> SimulatorRevision {
        if self.replaying {
            self.replay
                .front()
                .map_or(SimulatorRevision::CURRENT, |action| action.simulator_revision)
        } else {
            SimulatorRevision::CURRENT
        }
    }

    fn active_priority_prompt_policy(&self) -> PriorityPromptPolicy {
        if self.replaying {
            self.replay
                .front()
                .map_or(self.priority_policy, |action| action.priority_prompt_policy)
        } else {
            self.priority_policy
        }
    }

    fn auto_resolves_single_answer(&self) -> bool {
        match self.active_simulator_revision() {
            SimulatorRevision::LegacyV1 | SimulatorRevision::SkipPolicyV1 => false,
            SimulatorRevision::AutoResolveV1
            | SimulatorRevision::BoundedMenuV1
            | SimulatorRevision::QaFixesV1
            | SimulatorRevision::PacingV1 => true,
        }
    }

    fn fail_replay(&mut self, error: MtgError) {
        let _ = self.tx.send(EngineEvent::ReplayFailed { error });
        self.stop.store(true, Ordering::SeqCst);
    }

    fn start_turn(&mut self, turn: u32) {
        self.current_turn = turn;
        self.event_cursor = 0;
        self.pass_memory.borrow_mut().clear();
        self.optional_trigger_answer = None;
    }

    fn drain_events(&mut self, game: &GameState) -> Vec<RawGameEvent> {
        extract_new_events(game, &mut self.event_cursor, self.current_turn)
    }

    fn ask(
        &mut self,
        game: &GameState,
        player: PlayerId,
        choices: GameActionChoices,
        reply_context: ReplyContext<'_>,
    ) -> Option<EngineReply> {
        self.ask_validated(game, player, choices, reply_context, DecisionValidation::None)
    }

    fn ask_validated(
        &mut self,
        game: &GameState,
        player: PlayerId,
        choices: GameActionChoices,
        reply_context: ReplyContext<'_>,
        validation: DecisionValidation,
    ) -> Option<EngineReply> {
        if self.stop.load(Ordering::SeqCst) {
            return None;
        }

        if self.replaying {
            if let Some(recorded) = self.replay.pop_front() {
                let index = self.replay_total - self.replay.len() - 1;
                let expected_seat = SeatId::from_index(player.index());
                if recorded.seat != expected_seat {
                    self.fail_replay(MtgError::ReplayDivergence {
                        index,
                        reason: format!(
                            "recorded seat {} does not match decision seat {expected_seat} under simulator revision {}",
                            recorded.seat, recorded.simulator_revision
                        ),
                    });
                    return None;
                }
                return match to_engine_reply(recorded.payload, reply_context) {
                    Ok(reply) => match validate_reply(game, player, validation, &reply) {
                        Ok(()) => {
                            configure_priority_analysis(self.active_simulator_revision());
                            let _ = self.tx.send(EngineEvent::ReplayProgress {
                                replayed: index + 1,
                                total: self.replay_total,
                            });
                            Some(reply)
                        }
                        Err(rejection) => {
                            self.fail_replay(MtgError::ReplayDivergence {
                                index,
                                reason: rejection.to_string(),
                            });
                            None
                        }
                    },
                    Err(error) => {
                        self.fail_replay(MtgError::ReplayDivergence {
                            index,
                            reason: error.to_string(),
                        });
                        None
                    }
                };
            }
            // Replay is done; drop events from the replayed prefix and go live.
            self.replaying = false;
            configure_priority_analysis(self.active_simulator_revision());
            let _ = self.drain_events(game);
        }

        let events = self.drain_events(game);
        if !events.is_empty() && self.tx.send(EngineEvent::Events { events }).is_err() {
            self.stop.store(true, Ordering::SeqCst);
            return None;
        }

        let action = PendingGameAction::new(GameActionId::new(), SeatId::from_index(player.index()), choices);
        let snapshot = snapshot(game);
        let (submission_tx, mut submission_rx) = mpsc::unbounded_channel();
        let event = EngineEvent::Decision(EngineDecisionRequest {
            action,
            snapshot,
            responder: EngineDecisionResponder { sender: submission_tx },
        });
        if self.tx.send(event).is_err() {
            self.stop.store(true, Ordering::SeqCst);
            return None;
        }

        loop {
            if self.stop.load(Ordering::SeqCst) {
                return None;
            }
            let Some(DecisionSubmission {
                action: accepted,
                verdict,
                ready,
            }) = submission_rx.blocking_recv()
            else {
                self.stop.store(true, Ordering::SeqCst);
                return None;
            };
            let reply = match to_engine_reply(accepted.into_payload(), reply_context) {
                Ok(reply) => reply,
                Err(error) => {
                    let _ = verdict.send(DecisionVerdict::Rejected(ActionRejection::other(error.to_string())));
                    continue;
                }
            };
            match validate_reply(game, player, validation, &reply) {
                Ok(()) => {
                    let _ = verdict.send(DecisionVerdict::Accepted);
                    let _ = ready.recv();
                    return Some(reply);
                }
                Err(rejection) => {
                    let _ = verdict.send(DecisionVerdict::Rejected(rejection));
                }
            }
        }
    }
}

impl ironsmith::decision::DecisionMaker for IronsmithDecisionBridge {
    fn decide_boolean(&mut self, game: &GameState, ctx: &BooleanContext) -> bool {
        let qa_fixes = self.qa_fixes_enabled();
        if qa_fixes && !player_in_game(game, ctx.player) {
            return false;
        }
        if self.auto_resolves_single_answer() {
            if let Some(value) = auto_boolean_choice(ctx) {
                return value;
            }
        }
        let trigger_key = qa_fixes.then(|| optional_trigger_key(game, ctx)).flatten();
        if let Some(key) = &trigger_key {
            if let Some((cached_key, answer)) = &self.optional_trigger_answer {
                if cached_key == key {
                    return *answer;
                }
            }
        }
        let choices = choices_boolean(game, ctx);
        let value = match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Boolean(value)) => value,
            _ => false,
        };
        if let Some(key) = trigger_key {
            self.optional_trigger_answer = Some((key, value));
        }
        value
    }

    fn decide_number(&mut self, game: &GameState, ctx: &NumberContext) -> u32 {
        if self.qa_fixes_enabled() && !player_in_game(game, ctx.player) {
            return ctx.min;
        }
        if self.auto_resolves_single_answer() {
            if let Some(value) = auto_number_choice(ctx) {
                return value;
            }
        }
        let choices = choices_number(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Number(value)) => value,
            _ => ctx.min,
        }
    }

    fn decide_text(&mut self, game: &GameState, ctx: &TextInputContext) -> String {
        if self.qa_fixes_enabled() && !player_in_game(game, ctx.player) {
            return ctx.initial_value.clone().unwrap_or_default();
        }
        if self.auto_resolves_single_answer() {
            if let Some(value) = auto_text_choice(ctx) {
                return value;
            }
        }
        let choices = choices_text(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Text(value)) => value,
            _ => ctx.initial_value.clone().unwrap_or_default(),
        }
    }

    fn decide_objects(&mut self, game: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        let qa_fixes = self.qa_fixes_enabled();
        if qa_fixes && !player_in_game(game, ctx.player) {
            return Vec::new();
        }
        let filtered = qa_fixes.then(|| filter_live_object_candidates(game, ctx)).flatten();
        let ctx = filtered.as_ref().unwrap_or(ctx);
        if self.auto_resolves_single_answer() {
            if let Some(ids) = auto_objects_choice(ctx) {
                return ids;
            }
        }
        let choices = choices_objects(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Objects(ids)) => ids,
            _ => Vec::new(),
        }
    }

    fn decide_options(&mut self, game: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        if self.qa_fixes_enabled() && !player_in_game(game, ctx.player) {
            return Vec::new();
        }
        if self.auto_resolves_single_answer() {
            if let Some(options) = auto_options_choice(ctx) {
                return options;
            }
        }
        let choices = choices_options(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Options(options)) => options,
            _ => Vec::new(),
        }
    }

    fn decide_mana_payment(&mut self, game: &GameState, ctx: &ManaPaymentContext) -> ManaPaymentResponse {
        if self.qa_fixes_enabled() && !player_in_game(game, ctx.player) {
            return ManaPaymentResponse::Cancel;
        }
        if is_unambiguous_mana_plan(&ctx.plan) {
            return auto_mana_payment_response(&ctx.plan);
        }
        let choices = choices_mana_payment(game, ctx);
        let reply_context = ReplyContext {
            mana_payment: Some(ctx),
            ..ReplyContext::default()
        };
        match self.ask(game, ctx.player, choices, reply_context) {
            Some(EngineReply::ManaPayment(response)) => response,
            _ => ManaPaymentResponse::Cancel,
        }
    }

    fn decide_order(&mut self, game: &GameState, ctx: &OrderContext) -> Vec<ObjectId> {
        if self.qa_fixes_enabled() && !player_in_game(game, ctx.player) {
            return ctx.items.iter().map(|(id, _)| *id).collect();
        }
        if self.auto_resolves_single_answer() {
            if let Some(ids) = auto_order_choice(ctx) {
                return ids;
            }
        }
        let choices = choices_order(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Objects(ids)) => ids,
            _ => ctx.items.iter().map(|(id, _)| *id).collect(),
        }
    }

    fn decide_attackers(&mut self, game: &GameState, ctx: &AttackersContext) -> Vec<AttackerDeclaration> {
        if self.qa_fixes_enabled() && !player_in_game(game, ctx.player) {
            return Vec::new();
        }
        if self.auto_resolves_single_answer() {
            if let Some(attackers) = auto_attackers_choice(ctx) {
                return attackers;
            }
        } else if ctx.attacker_options.is_empty() {
            return Vec::new();
        }
        let choices = choices_attackers(game, ctx);
        match self.ask_validated(
            game,
            ctx.player,
            choices,
            ReplyContext::default(),
            DecisionValidation::Attackers,
        ) {
            Some(EngineReply::Attackers(attackers)) => attackers,
            _ => Vec::new(),
        }
    }

    fn decide_blockers(&mut self, game: &GameState, ctx: &BlockersContext) -> Vec<BlockerDeclaration> {
        let qa_fixes = self.qa_fixes_enabled();
        if qa_fixes && !player_in_game(game, ctx.player) {
            return Vec::new();
        }
        if let Some(blockers) = auto_blockers_choice(ctx) {
            if qa_fixes && !self.is_replaying() {
                let seat = SeatId::from_index(ctx.player.index());
                self.push_event(RawGameEvent {
                    turn: game.turn.turn_number,
                    kind: "DeclareBlockersAutoResolved".to_owned(),
                    actor: Some(seat),
                    object: None,
                    source: None,
                    summary: "Declare blockers: no legal blocks; resolved automatically".to_owned(),
                    amount: None,
                    life: None,
                });
            }
            return blockers;
        }
        let choices = choices_blockers(game, ctx);
        match self.ask_validated(
            game,
            ctx.player,
            choices,
            ReplyContext::default(),
            DecisionValidation::Blockers,
        ) {
            Some(EngineReply::Blockers(blockers)) => blockers,
            _ => Vec::new(),
        }
    }

    fn decide_distribute(&mut self, game: &GameState, ctx: &DistributeContext) -> Vec<(Target, u32)> {
        if self.qa_fixes_enabled() && !player_in_game(game, ctx.player) {
            return Vec::new();
        }
        if self.auto_resolves_single_answer() {
            if let Some(distribution) = auto_distribution_choice(ctx) {
                return distribution;
            }
        }
        let choices = choices_distribution(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Distribution(distribution)) => distribution,
            _ => Vec::new(),
        }
    }

    fn decide_colors(&mut self, game: &GameState, ctx: &ColorsContext) -> Vec<IronsmithColor> {
        if self.qa_fixes_enabled() && !player_in_game(game, ctx.player) {
            return vec![IronsmithColor::Green; ctx.count as usize];
        }
        if let Some(colors) = auto_color_choice(ctx) {
            return colors;
        }
        let choices = choices_colors(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Colors(colors)) => colors,
            _ => vec![IronsmithColor::Green; ctx.count as usize],
        }
    }

    fn decide_counters(&mut self, game: &GameState, ctx: &CountersContext) -> Vec<(CounterType, u32)> {
        if self.qa_fixes_enabled() && !player_in_game(game, ctx.player) {
            return Vec::new();
        }
        if self.auto_resolves_single_answer() {
            if let Some(counters) = auto_counters_choice(ctx) {
                return counters;
            }
        }
        let choices = choices_counters(game, ctx);
        let reply_context = ReplyContext {
            counters: Some(ctx),
            ..ReplyContext::default()
        };
        match self.ask(game, ctx.player, choices, reply_context) {
            Some(EngineReply::Counters(counters)) => counters,
            _ => Vec::new(),
        }
    }

    fn decide_partition(&mut self, game: &GameState, ctx: &PartitionContext) -> Vec<ObjectId> {
        if self.qa_fixes_enabled() && !player_in_game(game, ctx.player) {
            return Vec::new();
        }
        if self.auto_resolves_single_answer() {
            if let Some(ids) = auto_partition_choice(ctx) {
                return ids;
            }
        }
        let choices = choices_partition(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Partition(ids)) => ids,
            _ => Vec::new(),
        }
    }

    fn decide_proliferate(&mut self, game: &GameState, ctx: &ProliferateContext) -> ProliferateResponse {
        if self.qa_fixes_enabled() && !player_in_game(game, ctx.player) {
            return ProliferateResponse::default();
        }
        if self.auto_resolves_single_answer() {
            if let Some(response) = auto_proliferate_choice(ctx) {
                return response;
            }
        }
        let choices = choices_proliferate(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Proliferate(response)) => response,
            _ => ProliferateResponse::default(),
        }
    }

    fn decide_priority(&mut self, game: &GameState, ctx: &PriorityContext) -> LegalAction {
        let revision = self.active_simulator_revision();
        if revision.uses_qa_fixes() && !player_in_game(game, ctx.player) {
            return LegalAction::PassPriority;
        }
        let active_policy = self.active_priority_prompt_policy();
        let skip_empty_stack =
            revision != SimulatorRevision::LegacyV1 && active_policy == PriorityPromptPolicy::SkipEmptyStackPasses;
        let auto_passes_enabled = revision.uses_auto_passes();
        let seat = SeatId::from_index(ctx.player.index());
        if auto_passes_enabled {
            let mut memory = self.pass_memory.borrow_mut();
            if let Some(auto) = memory.auto_passes.get(&seat) {
                if auto.is_expired(game, revision.uses_qa_fixes()) {
                    memory.auto_passes.remove(&seat);
                } else {
                    return LegalAction::PassPriority;
                }
            }
        }
        if auto_passes_enabled && !game.stack.is_empty() {
            self.pass_memory.borrow_mut().last_passes.remove(&seat);
        }
        let filtered_ctx = skip_empty_stack.then(|| filter_proven_priority_context(game, ctx)).flatten();
        let ctx = filtered_ctx.as_ref().unwrap_or(ctx);
        let choices = choices_priority(game, ctx);
        let mut signature = None;
        if let GameActionChoices::Priority { actions } = &choices {
            // Mana abilities alone are never a reason to wake a seat: casting a
            // spell pays its own mana, and pre-tapping lands just loses mana.
            if actions
                .iter()
                .all(|action| action.kind == "pass_priority" || action.kind == "activate_mana_ability")
            {
                return LegalAction::PassPriority;
            }
            if skip_empty_stack {
                let skip = match revision {
                    SimulatorRevision::LegacyV1 => false,
                    SimulatorRevision::SkipPolicyV1 => should_skip_non_active_priority_skip_policy_v1(game, ctx.player, actions),
                    SimulatorRevision::AutoResolveV1 | SimulatorRevision::BoundedMenuV1 => {
                        should_skip_non_active_priority(game, ctx.player, actions)
                    }
                    SimulatorRevision::QaFixesV1 | SimulatorRevision::PacingV1 => {
                        should_skip_non_active_priority(game, ctx.player, actions)
                            || should_skip_trigger_batch_priority(game, ctx.player, actions)
                    }
                };
                if skip {
                    return LegalAction::PassPriority;
                }
            }
            if skip_empty_stack && game.stack.is_empty() {
                let current = priority_pass_signature(revision, game, actions);
                if self.pass_memory.borrow().last_passes.get(&seat) == Some(&current) {
                    return LegalAction::PassPriority;
                }
                signature = Some(current);
            }
            trace_priority_prompt(seat, game, actions);
        }
        let reply_context = ReplyContext {
            priority: Some(ctx),
            ..ReplyContext::default()
        };
        let mut passed_until = false;
        let action = match self.ask(game, ctx.player, choices, reply_context) {
            Some(EngineReply::Priority(action)) => action,
            Some(EngineReply::PassUntil(until)) => {
                if auto_passes_enabled {
                    passed_until = true;
                    self.pass_memory
                        .borrow_mut()
                        .auto_passes
                        .insert(seat, AutoPassState::capture(until, game));
                }
                LegalAction::PassPriority
            }
            _ => LegalAction::PassPriority,
        };
        match (&signature, matches!(action, LegalAction::PassPriority), passed_until) {
            (Some(signature), true, false) => {
                self.pass_memory.borrow_mut().last_passes.insert(seat, signature.clone());
            }
            _ => {
                self.pass_memory.borrow_mut().last_passes.remove(&seat);
            }
        }
        action
    }

    fn decide_targets(&mut self, game: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        if self.qa_fixes_enabled() && !player_in_game(game, ctx.player) {
            return Vec::new();
        }
        if self.auto_resolves_single_answer() {
            if let Some(targets) = auto_targets_choice(ctx) {
                return targets;
            }
        }
        let choices = choices_targets(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Targets(targets)) => targets,
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use ironsmith::decision::DecisionMaker;

    use super::*;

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
        use ironsmith::{decision::DecisionMaker, decisions::context::SelectableObject};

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

    #[test]
    fn lazy_priority_skip_truth_table_matches_knights_pod_client() {
        let seat = SeatId::from_index(0);
        let other = SeatId::from_index(1);
        let mut memory = PriorityPassMemory::default();

        memory.last_passes.insert(
            seat,
            PriorityPassSignature::AutoResolveV1 {
                active_player: seat,
                turn_number: 1,
                stack_empty: true,
                actions: Vec::new(),
            },
        );
        assert!(memory.skip_lazy_priority_for(Some(seat), other, seat));
        assert!(!memory.last_passes.contains_key(&seat));
        assert!(!memory.skip_lazy_priority_for(Some(other), other, seat));
        assert!(memory.skip_lazy_priority_for(None, other, seat));
        assert!(!memory.skip_lazy_priority_for(None, seat, seat));

        memory.auto_passes.insert(
            seat,
            AutoPassState {
                until: PassUntil::TurnEnd,
                turn_number: 1,
                phase: Phase::FirstMain,
                stack: Vec::new(),
            },
        );
        assert!(!memory.skip_lazy_priority_for(Some(seat), other, seat));
        assert!(!memory.skip_lazy_priority_for(None, other, seat));
    }
}
