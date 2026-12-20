use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

use agent_knights_core::{
    AcceptedGameAction, GameActionChoices, GameActionId, GameActionPayload, GameOutcome, PendingGameAction, PriorityActionView,
    PriorityPromptPolicy, SeatId,
};
use ironsmith::{
    CombatState, ExecutionProgress, GameResult, ObjectId, PlayerId, TriggerQueue, Zone,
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
    game_state::{Phase, Target},
    mana_payment::ManaPaymentResponse,
    object::CounterType,
};
use tokio::sync::{mpsc, oneshot};

use crate::{
    catalog::CardCatalog,
    decision::{
        EngineReply, ReplyContext, auto_color_choice, auto_mana_payment_response, choices_attackers, choices_blockers,
        choices_boolean, choices_colors, choices_counters, choices_distribution, choices_mana_payment, choices_number,
        choices_objects, choices_options, choices_order, choices_partition, choices_priority, choices_proliferate,
        choices_targets, choices_text, is_unambiguous_mana_plan, to_engine_reply,
    },
    deck::EngineSetup,
    error::{MtgError, MtgResult},
    event::{RawGameEvent, extract_new_events},
    state::{EngineSnapshot, snapshot},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineOutcome {
    pub outcome: Option<GameOutcome>,
    pub error: Option<String>,
}

pub struct EngineDecisionResponder {
    sender: oneshot::Sender<AcceptedGameAction>,
}

impl EngineDecisionResponder {
    pub fn send(self, action: AcceptedGameAction) -> Result<(), AcceptedGameAction> {
        self.sender.send(action).map_err(|action| action)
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

#[derive(Clone)]
pub struct IronsmithEngine {
    catalog: Arc<CardCatalog>,
}

impl IronsmithEngine {
    pub fn new(catalog: Arc<CardCatalog>) -> Self { Self { catalog } }

    fn spawn_with_replay(&self, setup: EngineSetup, replay: Option<Vec<ReplayAction>>) -> MtgResult<EngineSession> {
        let (tx, rx) = mpsc::unbounded_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let catalog = self.catalog.clone();
        let stop_thread = stop.clone();
        let join = thread::Builder::new()
            .name("agent-knights-engine".to_owned())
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
        match step.clone() {
            FakeEngineStep::Events { events } => {
                if !replaying && tx.send(EngineEvent::Events { events }).is_err() {
                    return;
                }
            }
            FakeEngineStep::Decision { action, snapshot } => {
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

                let (reply_tx, reply_rx) = oneshot::channel();
                let event = EngineEvent::Decision(EngineDecisionRequest {
                    action,
                    snapshot: snapshot.unwrap_or_default(),
                    responder: EngineDecisionResponder { sender: reply_tx },
                });
                if tx.send(event).is_err() {
                    return;
                }
                match reply_rx.blocking_recv() {
                    Ok(accepted) => {
                        if let Ok(mut replies) = replies.lock() {
                            replies.push(accepted.into_payload());
                        }
                    }
                    Err(_) => return,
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
        has_pass,
        has_pregame,
    )
}

fn should_skip_non_active_flags(
    stack_empty: bool,
    player_is_active: bool,
    phase: Phase,
    has_pass: bool,
    has_pregame: bool,
) -> bool {
    stack_empty && !player_is_active && !matches!(phase, Phase::Combat | Phase::Ending) && has_pass && !has_pregame
}

fn priority_signature(game: &GameState, actions: &[PriorityActionView]) -> PrioritySignature {
    PrioritySignature {
        active_player: SeatId::from_index(game.turn.active_player.index()),
        turn_number: game.turn.turn_number,
        phase: game.turn.phase,
        actions: actions
            .iter()
            .map(|action| (action.kind.clone(), action.label.clone()))
            .collect(),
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
struct PrioritySignature {
    active_player: SeatId,
    turn_number: u32,
    phase: Phase,
    actions: Vec<(String, String)>,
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
    last_priority_passes: HashMap<SeatId, PrioritySignature>,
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
            last_priority_passes: HashMap::new(),
        }
    }

    fn is_replaying(&self) -> bool { self.replaying }

    fn replay_remaining(&self) -> usize { self.replay.len() }

    fn fail_replay(&mut self, error: MtgError) {
        let _ = self.tx.send(EngineEvent::ReplayFailed { error });
        self.stop.store(true, Ordering::SeqCst);
    }

    fn start_turn(&mut self, turn: u32) {
        self.current_turn = turn;
        self.event_cursor = 0;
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
                        reason: format!("recorded seat {} does not match decision seat {expected_seat}", recorded.seat),
                    });
                    return None;
                }
                return match to_engine_reply(recorded.payload, reply_context) {
                    Ok(reply) => {
                        let _ = self.tx.send(EngineEvent::ReplayProgress {
                            replayed: index + 1,
                            total: self.replay_total,
                        });
                        Some(reply)
                    }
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
            let _ = self.drain_events(game);
        }

        let events = self.drain_events(game);
        if !events.is_empty() && self.tx.send(EngineEvent::Events { events }).is_err() {
            self.stop.store(true, Ordering::SeqCst);
            return None;
        }

        let action = PendingGameAction::new(GameActionId::new(), SeatId::from_index(player.index()), choices);
        let snapshot = snapshot(game);
        let (reply_tx, reply_rx) = oneshot::channel();
        let event = EngineEvent::Decision(EngineDecisionRequest {
            action,
            snapshot,
            responder: EngineDecisionResponder { sender: reply_tx },
        });
        if self.tx.send(event).is_err() {
            self.stop.store(true, Ordering::SeqCst);
            return None;
        }

        match reply_rx.blocking_recv() {
            Ok(accepted) => match to_engine_reply(accepted.into_payload(), reply_context) {
                Ok(reply) => Some(reply),
                Err(_) => {
                    self.stop.store(true, Ordering::SeqCst);
                    None
                }
            },
            Err(_) => {
                self.stop.store(true, Ordering::SeqCst);
                None
            }
        }
    }
}

impl ironsmith::decision::DecisionMaker for IronsmithDecisionBridge {
    fn decide_boolean(&mut self, game: &GameState, ctx: &BooleanContext) -> bool {
        let choices = choices_boolean(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Boolean(value)) => value,
            _ => false,
        }
    }

    fn decide_number(&mut self, game: &GameState, ctx: &NumberContext) -> u32 {
        let choices = choices_number(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Number(value)) => value,
            _ => ctx.min,
        }
    }

    fn decide_text(&mut self, game: &GameState, ctx: &TextInputContext) -> String {
        let choices = choices_text(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Text(value)) => value,
            _ => ctx.initial_value.clone().unwrap_or_default(),
        }
    }

    fn decide_objects(&mut self, game: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        let choices = choices_objects(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Objects(ids)) => ids,
            _ => Vec::new(),
        }
    }

    fn decide_options(&mut self, game: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        let choices = choices_options(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Options(options)) => options,
            _ => Vec::new(),
        }
    }

    fn decide_mana_payment(&mut self, game: &GameState, ctx: &ManaPaymentContext) -> ManaPaymentResponse {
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
        let choices = choices_order(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Objects(ids)) => ids,
            _ => ctx.items.iter().map(|(id, _)| *id).collect(),
        }
    }

    fn decide_attackers(&mut self, game: &GameState, ctx: &AttackersContext) -> Vec<AttackerDeclaration> {
        if ctx.attacker_options.is_empty() {
            return Vec::new();
        }
        let choices = choices_attackers(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Attackers(attackers)) => attackers,
            _ => Vec::new(),
        }
    }

    fn decide_blockers(&mut self, game: &GameState, ctx: &BlockersContext) -> Vec<BlockerDeclaration> {
        if ctx.blocker_options.is_empty() || ctx.blocker_options.iter().all(|option| option.valid_blockers.is_empty()) {
            return Vec::new();
        }
        let choices = choices_blockers(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Blockers(blockers)) => blockers,
            _ => Vec::new(),
        }
    }

    fn decide_distribute(&mut self, game: &GameState, ctx: &DistributeContext) -> Vec<(Target, u32)> {
        let choices = choices_distribution(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Distribution(distribution)) => distribution,
            _ => Vec::new(),
        }
    }

    fn decide_colors(&mut self, game: &GameState, ctx: &ColorsContext) -> Vec<IronsmithColor> {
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
        let choices = choices_partition(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Partition(ids)) => ids,
            _ => Vec::new(),
        }
    }

    fn decide_proliferate(&mut self, game: &GameState, ctx: &ProliferateContext) -> ProliferateResponse {
        let choices = choices_proliferate(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Proliferate(response)) => response,
            _ => ProliferateResponse::default(),
        }
    }

    fn decide_priority(&mut self, game: &GameState, ctx: &PriorityContext) -> LegalAction {
        let skip_empty_stack = self.priority_policy == PriorityPromptPolicy::SkipEmptyStackPasses;
        let filtered_ctx = skip_empty_stack.then(|| filter_proven_priority_context(game, ctx)).flatten();
        let ctx = filtered_ctx.as_ref().unwrap_or(ctx);
        let seat = SeatId::from_index(ctx.player.index());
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
            if skip_empty_stack && should_skip_non_active_priority(game, ctx.player, actions) {
                return LegalAction::PassPriority;
            }
            if skip_empty_stack && game.stack.is_empty() {
                let current = priority_signature(game, actions);
                if self.last_priority_passes.get(&seat) == Some(&current) {
                    return LegalAction::PassPriority;
                }
                signature = Some(current);
            }
        }
        let reply_context = ReplyContext {
            priority: Some(ctx),
            ..ReplyContext::default()
        };
        let action = match self.ask(game, ctx.player, choices, reply_context) {
            Some(EngineReply::Priority(action)) => action,
            _ => LegalAction::PassPriority,
        };
        match (&signature, matches!(action, LegalAction::PassPriority)) {
            (Some(signature), true) => {
                self.last_priority_passes.insert(seat, signature.clone());
            }
            _ => {
                self.last_priority_passes.remove(&seat);
            }
        }
        action
    }

    fn decide_targets(&mut self, game: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        let choices = choices_targets(game, ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Targets(targets)) => targets,
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_active_empty_stack_priority_is_skipped_outside_combat_and_ending() {
        assert!(should_skip_non_active_flags(true, false, Phase::FirstMain, true, false));
        assert!(should_skip_non_active_flags(true, false, Phase::NextMain, true, false));
        assert!(should_skip_non_active_flags(true, false, Phase::Beginning, true, false));
        assert!(!should_skip_non_active_flags(false, false, Phase::FirstMain, true, false));
        assert!(!should_skip_non_active_flags(true, true, Phase::FirstMain, true, false));
        assert!(!should_skip_non_active_flags(true, false, Phase::Combat, true, false));
        assert!(!should_skip_non_active_flags(true, false, Phase::Ending, true, false));
        assert!(!should_skip_non_active_flags(true, false, Phase::FirstMain, false, false));
        assert!(!should_skip_non_active_flags(true, false, Phase::Beginning, true, true));
    }
}
