use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock,
    },
};

use agent_knights_core::{
    ActionRejection, GameActionChoices, GameActionId, PassUntil, PendingGameAction, PriorityActionView, PriorityPromptPolicy,
    PrioritySkipRuleSet, SeatId, SimulatorRevision,
};
use ironsmith::{
    color::Color as IronsmithColor,
    decision::LegalAction,
    decisions::{
        context::{
            AttackersContext, BlockersContext, BooleanContext, ColorsContext, CountersContext, DistributeContext,
            ManaPaymentContext, NumberContext, OrderContext, PartitionContext, PriorityContext, ProliferateContext,
            SelectObjectsContext, SelectOptionsContext, SelectableObject, TargetsContext, TextInputContext,
        },
        spec::{AttackerDeclaration, BlockerDeclaration},
        ProliferateResponse,
    },
    engine::prelude::GameState,
    game_state::{Phase, Step, Target},
    mana_payment::ManaPaymentResponse,
    object::CounterType,
    ObjectId, PlayerId,
};
use tokio::sync::mpsc;

use super::{
    configure_priority_analysis, recv_decision_submission,
    validation::{validate_reply, DecisionValidation},
    wait_for_commit_ack, DecisionSubmission, DecisionVerdict, EngineDecisionRequest, EngineDecisionResponder, EngineEvent,
    ReplayAction,
};
use crate::{
    decision::{
        auto_attackers_choice, auto_blockers_choice, auto_boolean_choice, auto_color_choice, auto_counters_choice,
        auto_distribution_choice, auto_mana_payment_response, auto_number_choice, auto_objects_choice, auto_options_choice,
        auto_order_choice, auto_partition_choice, auto_proliferate_choice, auto_targets_choice, auto_text_choice,
        choices_attackers, choices_blockers, choices_boolean, choices_colors, choices_counters, choices_distribution,
        choices_mana_payment, choices_number, choices_objects, choices_options, choices_order, choices_partition,
        choices_priority, choices_proliferate, choices_targets, choices_text, filter_live_object_candidates, is_pass_priority,
        is_unambiguous_mana_plan, to_engine_reply_accepted, to_engine_reply_reason, EngineReply, ReplyContext,
    },
    error::{MtgError, ReplayDivergenceReason},
    event::{extract_new_events, RawGameEvent},
    state::snapshot,
};

pub fn filter_proven_priority_context(game: &GameState, ctx: &PriorityContext) -> Option<PriorityContext> {
    let proven = ctx.payment_proven_actions.as_ref()?;
    let actions: Vec<LegalAction> = ctx
        .actions
        .iter()
        .filter(|action| is_pass_priority(action) || proven.contains(action))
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

pub fn should_skip_non_active_priority(game: &GameState, player: PlayerId, actions: &[PriorityActionView]) -> bool {
    let has_pass = actions.iter().any(PriorityActionView::is_pass_priority);
    let has_pregame = actions.iter().any(PriorityActionView::is_pregame_action);
    should_skip_non_active_flags(
        game.stack.is_empty(),
        player == game.turn.active_player,
        game.turn.phase,
        game.turn.step,
        has_pass,
        has_pregame,
    )
}

pub fn should_skip_non_active_flags(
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

pub fn should_skip_non_active_priority_skip_policy_v1(
    game: &GameState,
    player: PlayerId,
    actions: &[PriorityActionView],
) -> bool {
    let has_pass = actions.iter().any(PriorityActionView::is_pass_priority);
    let has_pregame = actions.iter().any(PriorityActionView::is_pregame_action);
    should_skip_non_active_flags_skip_policy_v1(
        game.stack.is_empty(),
        player == game.turn.active_player,
        game.turn.phase,
        has_pass,
        has_pregame,
    )
}

fn phase_is_combat_or_ending(phase: Phase) -> bool {
    match phase {
        Phase::Beginning | Phase::FirstMain | Phase::NextMain => false,
        Phase::Combat | Phase::Ending => true,
    }
}

pub fn should_skip_non_active_flags_skip_policy_v1(
    stack_empty: bool,
    player_is_active: bool,
    phase: Phase,
    has_pass: bool,
    has_pregame: bool,
) -> bool {
    stack_empty && !player_is_active && !phase_is_combat_or_ending(phase) && has_pass && !has_pregame
}

pub fn priority_pass_signature(
    revision: SimulatorRevision,
    game: &GameState,
    actions: &[PriorityActionView],
) -> PriorityPassSignature {
    match revision.profile().skip_rules {
        PrioritySkipRuleSet::SkipPolicyV1 => PriorityPassSignature::SkipPolicyV1 {
            active_player: SeatId::from_index(game.turn.active_player.index()),
            turn_number: game.turn.turn_number,
            phase: game.turn.phase,
            actions: actions
                .iter()
                .map(|action| (action.kind.clone(), action.label.clone()))
                .collect(),
        },
        PrioritySkipRuleSet::Disabled | PrioritySkipRuleSet::Expanded | PrioritySkipRuleSet::ExpandedWithTriggerBatch => {
            PriorityPassSignature::AutoResolveV1 {
                active_player: SeatId::from_index(game.turn.active_player.index()),
                turn_number: game.turn.turn_number,
                stack_empty: game.stack.is_empty(),
                actions: actions
                    .iter()
                    .filter(|action| !action.is_routine_priority_action())
                    .map(|action| (action.kind.clone(), action.label.clone()))
                    .collect(),
            }
        }
    }
}

fn stack_fingerprint(game: &GameState) -> Vec<(u64, Option<u64>)> {
    game.stack
        .iter()
        .map(|entry| (entry.object_id.0, entry.ability_id.map(|id| id.0)))
        .collect()
}

pub fn auto_pass_expired(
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

pub fn auto_pass_expired_with(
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
pub struct AutoPassState {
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
pub struct PriorityPassMemory {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PriorityPassSignature {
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
pub struct OptionalTriggerKey {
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
    let has_pass = actions.iter().any(PriorityActionView::is_pass_priority);
    has_pass
        && player != game.turn.active_player
        && game.stack.len() > 1
        && game
            .stack
            .iter()
            .all(|entry| entry.is_ability && entry.controller == game.turn.active_player)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PregameDecision {
    Keep,
    Mulligan,
}

pub struct IronsmithDecisionBridge {
    pub tx: mpsc::UnboundedSender<EngineEvent>,
    pub stop: Arc<AtomicBool>,
    pub event_cursor: usize,
    pub current_turn: u32,
    pub replay: std::collections::VecDeque<ReplayAction>,
    pub replay_total: usize,
    pub replaying: bool,
    pub priority_policy: PriorityPromptPolicy,
    pub pass_memory: Rc<RefCell<PriorityPassMemory>>,
    pub optional_trigger_answer: Option<(OptionalTriggerKey, bool)>,
}

impl IronsmithDecisionBridge {
    pub fn new(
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

    pub fn is_replaying(&self) -> bool { self.replaying }

    fn qa_fixes_enabled(&self) -> bool { self.active_simulator_revision().uses_qa_fixes() }

    fn push_event(&mut self, event: RawGameEvent) {
        if self.is_replaying() {
            return;
        }
        if self.tx.send(EngineEvent::Events { events: vec![event] }).is_err() {
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    pub fn replay_remaining(&self) -> usize { self.replay.len() }

    /// Behavior revision for the decision currently being produced: the next
    /// recorded action's revision while replaying, current bridge revision live.
    pub fn active_simulator_revision(&self) -> SimulatorRevision {
        if self.replaying {
            self.replay
                .front()
                .map_or(SimulatorRevision::CURRENT, |action| action.simulator_revision)
        } else {
            SimulatorRevision::CURRENT
        }
    }

    pub fn active_priority_prompt_policy(&self) -> PriorityPromptPolicy {
        if self.replaying {
            self.replay
                .front()
                .map_or(self.priority_policy, |action| action.priority_prompt_policy)
        } else {
            self.priority_policy
        }
    }

    pub fn auto_resolves_single_answer(&self) -> bool { self.active_simulator_revision().auto_resolves_single_answer() }

    /// Whether this game uses the pregame mulligan coordinator.
    pub fn uses_pregame_mulligan(&self) -> bool { self.active_simulator_revision().uses_pregame_mulligan() }

    /// Emit a pregame history event (suppressed while replaying).
    pub fn push_pregame_event(&mut self, event: RawGameEvent) { self.push_event(event); }

    /// Advance the event cursor without emitting anything. Pregame mulligan
    /// shuffles, redraws, and bottoms involve hidden hand cards, so their raw
    /// zone-change/draw records must not reach history; the explicit public
    /// Mulligan/OpeningHandKept events carry the counts instead.
    pub fn discard_pending_events(&mut self, game: &GameState) { let _ = self.drain_events(game); }

    /// Ask a seat to keep its opening hand or take a mulligan. The offered
    /// choices reuse the existing `keep_opening_hand` / `take_mulligan` kinds so
    /// seat clients and the wire/MCP layers keep working unchanged. Returns
    /// `None` only when the engine is stopping (cancel, stop flag, or replay
    /// divergence).
    pub fn decide_mulligan(&mut self, game: &GameState, player: PlayerId, can_mulligan: bool) -> Option<PregameDecision> {
        let mut actions = vec![PriorityActionView {
            index: 0,
            kind: "keep_opening_hand".to_owned(),
            label: "Keep hand".to_owned(),
        }];
        let mut legal_actions = vec![LegalAction::KeepOpeningHand];
        if can_mulligan {
            actions.push(PriorityActionView {
                index: 1,
                kind: "take_mulligan".to_owned(),
                label: "Mulligan".to_owned(),
            });
            legal_actions.push(LegalAction::TakeMulligan);
        }
        let choices = GameActionChoices::Priority { actions };
        // The priority context only maps a submitted action index back to a
        // LegalAction; the offered views above are the mulligan actions.
        let Ok(priority) = PriorityContext::new(game, player, legal_actions) else {
            return Some(PregameDecision::Keep);
        };
        let context = ReplyContext {
            priority: Some(&priority),
            ..ReplyContext::default()
        };
        match self.ask_validated(game, player, choices, context, DecisionValidation::None) {
            Some(EngineReply::Priority(LegalAction::TakeMulligan)) => Some(PregameDecision::Mulligan),
            Some(_) => Some(PregameDecision::Keep),
            None => None,
        }
    }

    /// Ask a seat for `count` cards from its opening hand to put on the bottom
    /// of its library (London mulligan). The reply is normalized to hand order
    /// so the bottoming move is deterministic regardless of submission order.
    /// Returns `None` only when the engine is stopping.
    pub fn decide_cards_to_bottom(&mut self, game: &GameState, player: PlayerId, count: usize) -> Option<Vec<ObjectId>> {
        let hand = game.player(player).map(|seat| seat.hand.clone()).unwrap_or_default();
        let count = count.min(hand.len());
        if count == 0 {
            return Some(Vec::new());
        }
        let candidates = hand
            .iter()
            .copied()
            .map(|id| SelectableObject {
                id,
                name: game
                    .object(id)
                    .map(|object| object.name.to_string())
                    .unwrap_or_else(|| format!("card {}", id.0)),
                legal: true,
                selection_identity: None,
                reveal_policy: None,
            })
            .collect::<Vec<_>>();
        let description = format!(
            "Choose {} card{} from your opening hand to put on the bottom of your library",
            count,
            if count == 1 { "" } else { "s" }
        );
        let context = SelectObjectsContext::new(player, None, description, candidates, count, Some(count));
        let choices = choices_objects(game, &context);
        let selected = match self.ask(game, player, choices, ReplyContext::default()) {
            Some(EngineReply::Objects(ids)) => ids,
            Some(_) => Vec::new(),
            None => return None,
        };
        let mut chosen = hand
            .iter()
            .copied()
            .filter(|id| selected.contains(id))
            .take(count)
            .collect::<Vec<_>>();
        if chosen.len() < count {
            for id in &hand {
                if !chosen.contains(id) {
                    chosen.push(*id);
                    if chosen.len() == count {
                        break;
                    }
                }
            }
        }
        Some(chosen)
    }

    fn fail_replay(&mut self, error: MtgError) {
        let _ = self.tx.send(EngineEvent::ReplayFailed { error });
        self.stop.store(true, Ordering::SeqCst);
    }

    pub fn start_turn(&mut self, turn: u32, reset_event_cursor: bool) {
        self.current_turn = turn;
        if reset_event_cursor {
            self.event_cursor = 0;
        }
        self.pass_memory.borrow_mut().clear();
        self.optional_trigger_answer = None;
    }

    pub fn drain_events(&mut self, game: &GameState) -> Vec<RawGameEvent> {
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
                let _ = self.tx.send(EngineEvent::ReplaySnapshot {
                    index,
                    snapshot: snapshot(game),
                });
                let expected_seat = SeatId::from_index(player.index());
                if recorded.seat != expected_seat {
                    self.fail_replay(MtgError::ReplayDivergence {
                        index,
                        reason: ReplayDivergenceReason::SeatMismatchUnderRevision {
                            recorded: recorded.seat,
                            expected: expected_seat,
                            revision: recorded.simulator_revision,
                        },
                    });
                    return None;
                }
                return match to_engine_reply_reason(recorded.payload, reply_context) {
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
                                reason: ReplayDivergenceReason::Rejected(rejection),
                            });
                            None
                        }
                    },
                    Err(reason) => {
                        self.fail_replay(MtgError::ReplayDivergence {
                            index,
                            reason: ReplayDivergenceReason::InvalidAction(reason),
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
        let (submission_tx, submission_rx) = std::sync::mpsc::channel();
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
            let Some(DecisionSubmission {
                action: accepted,
                verdict,
                ready,
            }) = recv_decision_submission(&submission_rx, self.stop.as_ref())
            else {
                self.stop.store(true, Ordering::SeqCst);
                return None;
            };
            let reply = match to_engine_reply_accepted(accepted, reply_context) {
                Ok(reply) => reply,
                Err(error) => {
                    let _ = verdict.send(DecisionVerdict::Rejected(ActionRejection::other(error.to_string())));
                    continue;
                }
            };
            match validate_reply(game, player, validation, &reply) {
                Ok(()) => {
                    let _ = verdict.send(DecisionVerdict::Accepted);
                    wait_for_commit_ack(&ready, self.stop.as_ref());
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
        if self.auto_resolves_single_answer() {
            if let Some(blockers) = auto_blockers_choice(ctx) {
                if qa_fixes && !self.is_replaying() {
                    let seat = SeatId::from_index(ctx.player.index());
                    self.push_event(RawGameEvent {
                        turn: game.turn.turn_number,
                        kind: "DeclareBlockersAutoResolved".to_owned(),
                        category: agent_knights_core::HistoryEventCategory::Other,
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
        } else if ctx.blocker_options.is_empty() {
            return Vec::new();
        }
        let choices = choices_blockers(ctx);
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
        let choices = choices_proliferate(ctx);
        match self.ask(game, ctx.player, choices, ReplyContext::default()) {
            Some(EngineReply::Proliferate(response)) => response,
            _ => ProliferateResponse::default(),
        }
    }

    fn decide_priority(&mut self, game: &GameState, ctx: &PriorityContext) -> LegalAction {
        let revision = self.active_simulator_revision();
        let profile = revision.profile();
        if profile.qa_fixes && !player_in_game(game, ctx.player) {
            return LegalAction::PassPriority;
        }
        let active_policy = self.active_priority_prompt_policy();
        let skip_empty_stack =
            profile.skip_rules != PrioritySkipRuleSet::Disabled && active_policy == PriorityPromptPolicy::SkipEmptyStackPasses;
        let auto_passes_enabled = profile.auto_passes;
        let seat = SeatId::from_index(ctx.player.index());
        if auto_passes_enabled {
            let mut memory = self.pass_memory.borrow_mut();
            if let Some(auto) = memory.auto_passes.get(&seat) {
                if auto.is_expired(game, profile.qa_fixes) {
                    memory.auto_passes.remove(&seat);
                } else {
                    return LegalAction::PassPriority;
                }
            }
        }
        if auto_passes_enabled && !game.stack.is_empty() {
            self.pass_memory.borrow_mut().last_passes.remove(&seat);
        }
        let filtered_ctx = profile
            .proven_offers
            .then(|| filter_proven_priority_context(game, ctx))
            .flatten();
        let ctx = filtered_ctx.as_ref().unwrap_or(ctx);
        let choices = choices_priority(ctx);
        let mut signature = None;
        if let GameActionChoices::Priority { actions } = &choices {
            // Mana abilities alone are never a reason to wake a seat: casting a
            // spell pays its own mana, and pre-tapping lands just loses mana.
            if actions.iter().all(PriorityActionView::is_routine_priority_action) {
                return LegalAction::PassPriority;
            }
            if skip_empty_stack {
                let skip = match profile.skip_rules {
                    PrioritySkipRuleSet::Disabled => false,
                    PrioritySkipRuleSet::SkipPolicyV1 => {
                        should_skip_non_active_priority_skip_policy_v1(game, ctx.player, actions)
                    }
                    PrioritySkipRuleSet::Expanded => should_skip_non_active_priority(game, ctx.player, actions),
                    PrioritySkipRuleSet::ExpandedWithTriggerBatch => {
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
        match (&signature, is_pass_priority(&action), passed_until) {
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
    use agent_knights_core::PassUntil;
    use ironsmith::game_state::Phase;

    use super::*;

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
