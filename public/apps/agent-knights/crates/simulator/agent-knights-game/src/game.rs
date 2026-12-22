use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use agent_knights_core::{
    CommittedGameAction, CoreError, EventVisibility, FullGameState, GameActionId, GameActionPayload, GameActionsView,
    GameHistoryEvent, GameId, GameMessage, GameMetadata, GameStateView, GameStatus, GameStore, GameTimeline, HistoryPage,
    HistoryPageRequest, HistoryPayload, MessageId, MessagePage, MessagePageRequest, MessageRoundId, MessageRoundTrigger,
    MessageRoundView, MessageStore, NewHistoryEvent, PendingGameAction, PriorityPromptPolicy, SeatGameState, SeatId,
    SeatMetadata, SimulatorRevision, SubmissionOutcome, TableTalkMode, Token, TokenClaims, TokenRole, TokenSigner, UpdateBatch,
    UpdateCursor, UpdateEvent, ViewerRole, turn_position,
};
use agent_knights_mtg::{
    DecisionVerdict, EngineDecisionRequest, EngineDecisionResponder, EngineEvent, EngineOutcome, EngineSession, EngineSnapshot,
    MtgError, RawGameEvent,
};
use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;
use tokio::sync::{Mutex as AsyncMutex, watch};

use crate::{
    error::{GameError, GameResult},
    state_view::{empty_public_state, full_state, public_state, public_state_for_seat, seat_state},
    updates::{UpdateAudience, UpdateLog},
};

pub type ReplayProgressCallback = Arc<dyn Fn(usize, usize) + Send + Sync>;

pub struct Game {
    pub id: GameId,
    token_signer: TokenSigner,
    timeline: Arc<dyn GameTimeline>,
    game_store: Option<Arc<dyn GameStore>>,
    message_store: Option<Arc<dyn MessageStore>>,
    state: Mutex<GameInner>,
    submit_lock: AsyncMutex<()>,
    message_lock: AsyncMutex<()>,
    update_notify: watch::Sender<UpdateCursor>,
    resume_ready: watch::Sender<bool>,
    engine_stop: Mutex<Option<Arc<AtomicBool>>>,
    message_timeout: Duration,
    action_timeout: Duration,
    silent_seats: BTreeSet<SeatId>,
    table_talk: TableTalkMode,
    simulator_revision: SimulatorRevision,
    priority_prompt_policy: PriorityPromptPolicy,
    replay_progress: Option<ReplayProgressCallback>,
}

struct GameInner {
    metadata: GameMetadata,
    snapshot: Option<EngineSnapshot>,
    pending: Option<PendingActionState>,
    messages: Vec<GameMessage>,
    round: Option<ActiveMessageRound>,
    updates: UpdateLog,
    seed: u64,
    open_table_talk_after_action: bool,
    replay_failure: Option<MtgError>,
}

struct PendingActionState {
    action: PendingGameAction,
    responder: EngineDecisionResponder,
    deadline: Option<ActionDeadline>,
}

enum ActionDeadline {
    Active(DateTime<Utc>),
    Paused(Duration),
}

impl PendingActionState {
    fn new(action: PendingGameAction, responder: EngineDecisionResponder, deadline: Option<ActionDeadline>) -> Self {
        let mut state = Self {
            action,
            responder,
            deadline,
        };
        state.project_deadline();
        state
    }

    fn project_deadline(&mut self) {
        self.action.expires_at = match self.deadline {
            Some(ActionDeadline::Active(expires_at)) => Some(expires_at),
            Some(ActionDeadline::Paused(_)) | None => None,
        };
    }

    fn pause(&mut self, now: DateTime<Utc>) -> bool {
        let remaining = match self.deadline {
            Some(ActionDeadline::Active(expires_at)) => (expires_at - now).max(Duration::zero()),
            Some(ActionDeadline::Paused(_)) | None => return false,
        };
        self.deadline = Some(ActionDeadline::Paused(remaining));
        self.project_deadline();
        true
    }

    fn resume(&mut self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let remaining = match self.deadline {
            Some(ActionDeadline::Paused(remaining)) => remaining,
            Some(ActionDeadline::Active(_)) | None => return None,
        };
        let expires_at = now + remaining;
        self.deadline = Some(ActionDeadline::Active(expires_at));
        self.project_deadline();
        Some(expires_at)
    }
}

struct ActiveMessageRound {
    round_id: MessageRoundId,
    current_responder: SeatId,
    last_message_id: MessageId,
    expires_at: DateTime<Utc>,
    consecutive_passes: usize,
    generation: u64,
    expired_seats: BTreeSet<SeatId>,
    trigger: MessageRoundTrigger,
}

impl ActiveMessageRound {
    fn view(&self) -> MessageRoundView {
        MessageRoundView {
            round_id: self.round_id,
            current_responder: self.current_responder,
            last_message_id: self.last_message_id,
            expires_at: self.expires_at,
            trigger: self.trigger,
        }
    }
}

impl Game {
    pub fn new(
        id: GameId,
        token_signer: TokenSigner,
        timeline: Arc<dyn GameTimeline>,
        game_store: Option<Arc<dyn GameStore>>,
        message_store: Option<Arc<dyn MessageStore>>,
        metadata: GameMetadata,
        seed: u64,
        message_timeout: Duration,
        action_timeout: Duration,
        silent_seats: BTreeSet<SeatId>,
        table_talk: TableTalkMode,
        simulator_revision: SimulatorRevision,
        priority_prompt_policy: PriorityPromptPolicy,
        replay_progress: Option<ReplayProgressCallback>,
    ) -> Self {
        let (update_notify, _) = watch::channel(UpdateCursor::from_raw(0));
        let (resume_ready, _) = watch::channel(false);
        Self {
            id,
            token_signer,
            timeline,
            game_store,
            message_store,
            state: Mutex::new(GameInner {
                metadata,
                snapshot: None,
                pending: None,
                messages: Vec::new(),
                round: None,
                updates: UpdateLog::new(),
                seed,
                open_table_talk_after_action: false,
                replay_failure: None,
            }),
            submit_lock: AsyncMutex::new(()),
            message_lock: AsyncMutex::new(()),
            update_notify,
            resume_ready,
            engine_stop: Mutex::new(None),
            message_timeout,
            action_timeout,
            silent_seats,
            table_talk,
            simulator_revision,
            priority_prompt_policy,
            replay_progress,
        }
    }

    pub async fn seed_greetings(&self, greetings: &[String]) -> GameResult<()> {
        let messages = {
            let inner = self.state.lock();
            let now = Utc::now();
            let mut messages = Vec::new();
            for (index, seat) in inner.metadata.seats.iter().enumerate() {
                let Some(text) = greetings.get(index).map(|text| text.trim()).filter(|text| !text.is_empty()) else {
                    continue;
                };
                messages.push(GameMessage {
                    message_id: MessageId::from_raw(inner.messages.len() as u64 + messages.len() as u64 + 1),
                    game_id: self.id,
                    seat: seat.seat,
                    player_name: seat.player_name.clone(),
                    text: text.to_owned(),
                    round: inner.metadata.round,
                    turn: inner.metadata.turn,
                    phase: None,
                    created_at: now,
                });
            }
            messages
        };
        if let Some(store) = &self.message_store {
            for message in &messages {
                store.append_message(message).await.map_err(GameError::Core)?;
            }
        }
        let cursor = {
            let mut inner = self.state.lock();
            for message in messages {
                inner
                    .updates
                    .append(UpdateAudience::All, UpdateEvent::MessagePosted(message.clone()));
                inner.messages.push(message);
            }
            inner.updates.latest()
        };
        self.update_notify.send_replace(cursor);
        Ok(())
    }

    pub fn metadata(&self) -> GameMetadata { self.state.lock().metadata.clone() }

    /// Give a resumed game a fresh update cursor epoch so cursors from before
    /// the restart never collide with the fresh update log.
    pub fn start_update_epoch(&self, epoch: u32) {
        let cursor = {
            let mut inner = self.state.lock();
            inner.updates = UpdateLog::with_epoch(epoch);
            inner.updates.latest()
        };
        self.update_notify.send_replace(cursor);
    }

    pub async fn load_messages(&self) -> GameResult<()> {
        let Some(store) = &self.message_store else {
            return Ok(());
        };
        let messages = store.messages_for_game(self.id).await.map_err(GameError::Core)?;
        self.state.lock().messages = messages;
        Ok(())
    }

    pub async fn wait_until_ready(&self) {
        let mut receiver = self.resume_ready.subscribe();
        loop {
            if *receiver.borrow() {
                return;
            }
            if receiver.changed().await.is_err() {
                return;
            }
        }
    }

    pub fn take_replay_failure(&self) -> Option<MtgError> { self.state.lock().replay_failure.take() }

    fn mark_ready(&self) { self.resume_ready.send_replace(true); }

    async fn persist_metadata(&self, metadata: &GameMetadata) {
        if let Some(store) = &self.game_store {
            if let Err(error) = store.update_game_metadata(metadata).await {
                eprintln!("warning: persist metadata for {}: {error}", self.id);
            }
        }
    }

    pub fn has_seat(&self, seat: SeatId) -> bool { self.state.lock().metadata.seats.iter().any(|entry| entry.seat == seat) }

    pub fn verify_token(&self, token: &Token) -> GameResult<TokenClaims> {
        self.token_signer.verify_for_game(token, self.id).map_err(GameError::Core)
    }

    pub fn verify_seat_token(&self, token: &agent_knights_core::SeatToken) -> GameResult<SeatId> {
        let claims = self.verify_token(token.as_token())?;
        match claims.role {
            TokenRole::Seat => {
                let seat = claims.seat.ok_or(CoreError::InvalidToken)?;
                if !self.has_seat(seat) {
                    return Err(CoreError::WrongTokenScope.into());
                }
                Ok(seat)
            }
            TokenRole::Spectator | TokenRole::Admin => Err(CoreError::WrongTokenScope.into()),
        }
    }

    pub fn public_state_view(&self) -> GameResult<GameStateView> {
        let inner = self.state.lock();
        Ok(GameStateView::Public(self.build_public_state(&inner, None, false)))
    }

    pub fn seat_state_view(&self, seat: SeatId) -> GameResult<GameStateView> {
        let inner = self.state.lock();
        let pending = inner.pending.as_ref().map(|pending| &pending.action);
        let state = match &inner.snapshot {
            Some(snapshot) => seat_state(self.id, inner.metadata.status, snapshot, seat, pending),
            None => SeatGameState {
                seat,
                public: self.build_public_state(&inner, Some(seat), true),
                hand: Vec::new(),
                pending_game_action: pending.cloned().filter(|action| action.seat == seat),
            },
        };
        Ok(GameStateView::Seat(state))
    }

    pub fn full_state_view(&self) -> GameResult<GameStateView> {
        let inner = self.state.lock();
        let pending = inner.pending.as_ref().map(|pending| &pending.action);
        let state = match &inner.snapshot {
            Some(snapshot) => full_state(self.id, inner.metadata.status, snapshot, pending, Some(inner.seed)),
            None => FullGameState {
                public: self.build_public_state(&inner, None, false),
                hidden: Vec::new(),
                pending_game_action: pending.cloned(),
                seed: Some(inner.seed),
            },
        };
        Ok(GameStateView::Full(state))
    }

    fn build_public_state(&self, inner: &GameInner, seat: Option<SeatId>, redact: bool) -> agent_knights_core::PublicGameState {
        if let Some(snapshot) = &inner.snapshot {
            if redact {
                public_state_for_seat(
                    self.id,
                    inner.metadata.status,
                    snapshot,
                    seat.unwrap_or(SeatId::from_index(0)),
                )
            } else {
                public_state(self.id, inner.metadata.status, snapshot)
            }
        } else {
            empty_public_state(
                self.id,
                inner.metadata.status,
                &inner.metadata.seats,
                inner.metadata.round,
                inner.metadata.turn,
                &inner.metadata.phase,
                inner.metadata.step.as_deref(),
                inner.metadata.active_seat,
                inner.metadata.priority_seat,
            )
        }
    }

    pub async fn history_page(
        &self,
        role: ViewerRole,
        viewer_seat: Option<SeatId>,
        page: &HistoryPageRequest,
    ) -> GameResult<HistoryPage> {
        self.timeline
            .history_page(self.id, page, role, viewer_seat)
            .await
            .map_err(GameError::Core)
    }

    pub fn messages_page(&self, page: &MessagePageRequest) -> GameResult<MessagePage> {
        let validated = MessagePageRequest::new(page.after, page.limit)?;
        let inner = self.state.lock();
        let mut messages: Vec<GameMessage> = inner
            .messages
            .iter()
            .filter(|message| validated.after.map_or(true, |after| message.message_id.raw() > after.raw()))
            .cloned()
            .collect();
        let has_more = messages.len() > validated.limit;
        messages.truncate(validated.limit);
        let next = if has_more {
            messages.last().map(|message| message.message_id)
        } else {
            None
        };
        let round = inner.round.as_ref().map(ActiveMessageRound::view);
        Ok(MessagePage { messages, next, round })
    }

    pub fn get_game_actions(&self, seat: SeatId) -> GameResult<GameActionsView> {
        let inner = self.state.lock();
        if inner.metadata.status.is_terminal() {
            return Ok(GameActionsView::Terminal {
                outcome: inner.metadata.outcome.clone(),
                error: inner.metadata.error.clone(),
            });
        }
        let eliminated = eliminated_seats(inner.snapshot.as_ref());
        let view = match inner.pending.as_ref() {
            Some(pending) if pending.action.seat == seat && !eliminated.contains(&seat) => {
                GameActionsView::Pending(pending.action.clone())
            }
            Some(_) | None => match inner.round.as_ref() {
                Some(round) if round.current_responder == seat && !eliminated.contains(&seat) => {
                    GameActionsView::MessagePending(round.view())
                }
                Some(_) | None => GameActionsView::Waiting,
            },
        };
        Ok(view)
    }

    pub async fn submit_game_action(
        &self,
        seat: SeatId,
        action_id: GameActionId,
        payload: GameActionPayload,
    ) -> GameResult<SubmissionOutcome> {
        let _submit_guard = self.submit_lock.lock().await;
        let (responder, accepted, payload_for_commit) = {
            let inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return Err(CoreError::GameFinished.into());
            }
            let pending = inner.pending.as_ref().ok_or(CoreError::NoPendingGameAction)?;
            if pending.action.action_id != action_id {
                return Err(CoreError::StaleGameAction(action_id).into());
            }
            if pending.action.seat != seat {
                return Err(CoreError::PendingPlayerMismatch {
                    expected: pending.action.seat,
                    actual: seat,
                }
                .into());
            }
            let accepted = pending.action.parse_submission(payload)?;
            let payload_for_commit = accepted.payload().clone();
            (pending.responder.clone(), accepted, payload_for_commit)
        };

        let mut pending = responder
            .begin(accepted)
            .map_err(|_| GameError::Engine("engine closed before receiving action".to_owned()))?;
        let (pending, verdict) = tokio::task::spawn_blocking(move || {
            let verdict = pending
                .receive_verdict()
                .map_err(|_| GameError::Engine("engine closed before receiving action".to_owned()))?;
            Ok::<_, GameError>((pending, verdict))
        })
        .await
        .map_err(|error| GameError::Engine(format!("engine decision task failed: {error}")))??;

        match verdict {
            DecisionVerdict::Rejected(rejection) => Err(CoreError::ActionRejected(rejection).into()),
            DecisionVerdict::Accepted => match self.commit_accepted_action(seat, action_id, &payload_for_commit).await {
                Ok(metadata) => {
                    pending.acknowledge();
                    self.persist_metadata(&metadata).await;
                    Ok(SubmissionOutcome { action_id, seat })
                }
                Err(error) => {
                    pending.acknowledge();
                    let message = error.to_string();
                    self.fail(message).await;
                    if let Some(flag) = self.engine_stop.lock().clone() {
                        flag.store(true, Ordering::SeqCst);
                    }
                    Err(error)
                }
            },
        }
    }

    async fn commit_accepted_action(
        &self,
        seat: SeatId,
        action_id: GameActionId,
        payload: &GameActionPayload,
    ) -> GameResult<GameMetadata> {
        let significant = {
            let inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return Err(CoreError::GameFinished.into());
            }
            let pending = inner.pending.as_ref().ok_or(CoreError::NoPendingGameAction)?;
            if pending.action.action_id != action_id {
                return Err(CoreError::StaleGameAction(action_id).into());
            }
            if pending.action.seat != seat {
                return Err(CoreError::PendingPlayerMismatch {
                    expected: pending.action.seat,
                    actual: seat,
                }
                .into());
            }
            pending.action.submission_is_significant(payload)
        };

        let committed = CommittedGameAction {
            game_id: self.id,
            action_id,
            seat,
            payload: payload.clone(),
            committed_at: Utc::now(),
            simulator_revision: Some(self.simulator_revision),
            priority_prompt_policy: Some(self.priority_prompt_policy),
        };
        if let Some(store) = &self.game_store {
            store.append_game_action(&committed).await.map_err(GameError::Core)?;
        }

        let mut inner = self.state.lock();
        if inner.metadata.status.is_terminal() {
            return Err(CoreError::GameFinished.into());
        }
        let pending = inner.pending.as_ref().ok_or(CoreError::NoPendingGameAction)?;
        if pending.action.action_id != action_id {
            return Err(CoreError::StaleGameAction(action_id).into());
        }
        if pending.action.seat != seat {
            return Err(CoreError::PendingPlayerMismatch {
                expected: pending.action.seat,
                actual: seat,
            }
            .into());
        }
        if significant && self.table_talk == TableTalkMode::SignificantEvent {
            inner.open_table_talk_after_action = true;
        }

        inner.pending.take();
        inner.metadata.pending_seat = None;
        inner.metadata.updated_at = Utc::now();
        Ok(inner.metadata.clone())
    }

    pub async fn send_message(self: &Arc<Self>, seat: SeatId, text: String) -> GameResult<GameMessage> {
        let _message_guard = self.message_lock.lock().await;
        let now = Utc::now();
        let (created, next, sender_eliminated) = {
            let inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return Err(CoreError::GameFinished.into());
            }
            if !inner.metadata.seats.iter().any(|entry| entry.seat == seat) {
                return Err(CoreError::WrongTokenScope.into());
            }
            let eliminated = eliminated_seats(inner.snapshot.as_ref());
            let sender_eliminated = eliminated.contains(&seat);
            let active_count = active_seat_count(&inner.metadata.seats, &self.silent_seats, &eliminated);
            // Eliminated seats keep voluntary table talk, but never join the
            // responder rotation or disturb an open round.
            let next = if !sender_eliminated && active_count > 1 {
                next_responder(&inner.metadata.seats, seat, &self.silent_seats, &eliminated)
            } else {
                None
            };
            if !sender_eliminated && let Some(round) = &inner.round {
                if round.expired_seats.contains(&seat) {
                    return Err(CoreError::MessagePriorityExpired.into());
                }
                if round.current_responder != seat {
                    return Err(CoreError::NotYourMessagePriority { seat }.into());
                }
            }

            let message_id = MessageId::from_raw(inner.messages.len() as u64 + 1);
            let player_name = inner
                .metadata
                .seats
                .iter()
                .find(|entry| entry.seat == seat)
                .map(|entry| entry.player_name.clone())
                .unwrap_or_else(|| format!("Seat {}", seat.index() + 1));
            let phase = if inner.metadata.phase.is_empty() {
                None
            } else {
                Some(inner.metadata.phase.clone())
            };
            let created = GameMessage {
                message_id,
                game_id: self.id,
                seat,
                player_name,
                text,
                round: inner.metadata.round,
                turn: inner.metadata.turn,
                phase,
                created_at: now,
            };
            (created, next, sender_eliminated)
        };
        if let Some(store) = &self.message_store {
            store.append_message(&created).await.map_err(GameError::Core)?;
        }

        let (cursor, timer, action_timer) = {
            let mut inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return Err(CoreError::GameFinished.into());
            }
            let message_id = created.message_id;
            inner.messages.push(created.clone());
            inner
                .updates
                .append(UpdateAudience::All, UpdateEvent::MessagePosted(created.clone()));

            let timer = if sender_eliminated {
                None
            } else {
                next.map(|next| {
                    let expires_at = now + self.message_timeout;
                    let (round_id, generation, round_view) = if let Some(round) = inner.round.as_mut() {
                        round.last_message_id = message_id;
                        round.consecutive_passes = 0;
                        round.current_responder = next;
                        round.expires_at = expires_at;
                        round.generation += 1;
                        round.expired_seats.remove(&next);
                        (round.round_id, round.generation, round.view())
                    } else {
                        let round_id = MessageRoundId::new();
                        let round = ActiveMessageRound {
                            round_id,
                            current_responder: next,
                            last_message_id: message_id,
                            expires_at,
                            consecutive_passes: 0,
                            generation: 1,
                            expired_seats: BTreeSet::new(),
                            trigger: MessageRoundTrigger::Manual,
                        };
                        let view = round.view();
                        inner.round = Some(round);
                        (round_id, 1, view)
                    };
                    inner
                        .updates
                        .append(UpdateAudience::Seat(next), UpdateEvent::MessagePriority(round_view));
                    (round_id, generation, next, message_id, expires_at)
                })
            };
            let mut action_timer = None;
            if !sender_eliminated {
                if timer.is_none() {
                    if let Some(round) = inner.round.take() {
                        inner.updates.append(
                            UpdateAudience::All,
                            UpdateEvent::MessageRoundClosed {
                                round_id: round.round_id,
                            },
                        );
                    }
                    action_timer = self.resume_pending_action(&mut inner, now);
                } else if inner.round.is_some() {
                    self.pause_pending_action(&mut inner, now);
                }
            }
            (inner.updates.latest(), timer, action_timer)
        };

        self.update_notify.send_replace(cursor);
        if let Some((round_id, generation, responder, message_id, expires_at)) = timer {
            self.schedule_message_timer(round_id, generation, responder, message_id, expires_at);
        }
        if let Some((action_id, action_seat, expires_at)) = action_timer {
            self.schedule_action_timer(action_id, action_seat, expires_at);
        }
        Ok(created)
    }

    /// Open a server-initiated table-talk window. Does nothing when a round is
    /// already open or fewer than two active seats remain.
    pub async fn open_message_round(self: &Arc<Self>, preferred_first: Option<SeatId>, trigger: MessageRoundTrigger) -> bool {
        let _message_guard = self.message_lock.lock().await;
        let now = Utc::now();
        let cursor;
        let timer;
        {
            let mut inner = self.state.lock();
            if inner.metadata.status.is_terminal() || inner.round.is_some() {
                return false;
            }
            let eliminated = eliminated_seats(inner.snapshot.as_ref());
            if active_seat_count(&inner.metadata.seats, &self.silent_seats, &eliminated) < 2 {
                return false;
            }
            let Some(first) = first_responder(&inner.metadata.seats, preferred_first, &self.silent_seats, &eliminated) else {
                return false;
            };
            let round_id = MessageRoundId::new();
            let last_message_id = inner
                .messages
                .last()
                .map(|message| message.message_id)
                .unwrap_or(MessageId::from_raw(0));
            let expires_at = now + self.message_timeout;
            let round = ActiveMessageRound {
                round_id,
                current_responder: first,
                last_message_id,
                expires_at,
                consecutive_passes: 0,
                generation: 1,
                expired_seats: BTreeSet::new(),
                trigger,
            };
            let view = round.view();
            inner.round = Some(round);
            self.pause_pending_action(&mut inner, now);
            inner
                .updates
                .append(UpdateAudience::Seat(first), UpdateEvent::MessagePriority(view));
            timer = (round_id, 1, first, last_message_id, expires_at);
            cursor = inner.updates.latest();
        }

        self.update_notify.send_replace(cursor);
        let (round_id, generation, responder, message_id, expires_at) = timer;
        self.schedule_message_timer(round_id, generation, responder, message_id, expires_at);
        true
    }

    pub async fn pass_message_priority(self: &Arc<Self>, seat: SeatId) -> GameResult<Option<MessageRoundView>> {
        let _message_guard = self.message_lock.lock().await;
        let mut timer = None;
        let mut action_timer = None;
        let mut next_view = None;
        let cursor;
        {
            let mut inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return Err(CoreError::GameFinished.into());
            }
            if !inner.metadata.seats.iter().any(|entry| entry.seat == seat) {
                return Err(CoreError::WrongTokenScope.into());
            }
            let eliminated = eliminated_seats(inner.snapshot.as_ref());
            let seat_count = active_seat_count(&inner.metadata.seats, &self.silent_seats, &eliminated);
            let next = next_responder(&inner.metadata.seats, seat, &self.silent_seats, &eliminated);
            let Some(round) = inner.round.as_ref() else {
                return Err(CoreError::NotYourMessagePriority { seat }.into());
            };
            if round.expired_seats.contains(&seat) {
                return Err(CoreError::MessagePriorityExpired.into());
            }
            if round.current_responder != seat {
                return Err(CoreError::NotYourMessagePriority { seat }.into());
            }
            let round_id = round.round_id;

            let mut closed = false;
            let mut advanced = None;
            {
                let round = inner.round.as_mut().expect("round checked above");
                round.consecutive_passes += 1;
                if round.consecutive_passes >= seat_count || next.is_none() {
                    closed = true;
                } else if let Some(next) = next {
                    let expires_at = Utc::now() + self.message_timeout;
                    round.current_responder = next;
                    round.expires_at = expires_at;
                    round.generation += 1;
                    round.expired_seats.remove(&next);
                    let view = round.view();
                    advanced = Some((round.generation, next, round.last_message_id, expires_at, view));
                }
            }

            if closed {
                inner.round = None;
                inner
                    .updates
                    .append(UpdateAudience::All, UpdateEvent::MessageRoundClosed { round_id });
                action_timer = self.resume_pending_action(&mut inner, Utc::now());
            } else if let Some((generation, next, message_id, expires_at, view)) = advanced {
                timer = Some((round_id, generation, next, message_id, expires_at));
                next_view = Some(view.clone());
                inner
                    .updates
                    .append(UpdateAudience::Seat(next), UpdateEvent::MessagePriority(view));
            }
            cursor = inner.updates.latest();
        }

        self.update_notify.send_replace(cursor);
        if let Some((round_id, generation, responder, message_id, expires_at)) = timer {
            self.schedule_message_timer(round_id, generation, responder, message_id, expires_at);
        }
        if let Some((action_id, action_seat, expires_at)) = action_timer {
            self.schedule_action_timer(action_id, action_seat, expires_at);
        }
        Ok(next_view)
    }

    fn schedule_message_timer(
        self: &Arc<Self>,
        round_id: MessageRoundId,
        generation: u64,
        seat: SeatId,
        message_id: MessageId,
        expires_at: DateTime<Utc>,
    ) {
        let game = self.clone();
        tokio::spawn(async move {
            let wait = (expires_at - Utc::now()).to_std().unwrap_or(std::time::Duration::ZERO);
            tokio::time::sleep(wait).await;
            game.expire_message_priority(round_id, generation, seat, message_id, expires_at)
                .await;
        });
    }

    async fn expire_message_priority(
        self: &Arc<Self>,
        round_id: MessageRoundId,
        generation: u64,
        seat: SeatId,
        message_id: MessageId,
        expires_at: DateTime<Utc>,
    ) {
        let _message_guard = self.message_lock.lock().await;
        let mut timer = None;
        let mut action_timer = None;
        let cursor;
        {
            let mut inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return;
            }
            let Some(round) = inner.round.as_ref() else {
                return;
            };
            if round.round_id != round_id || round.generation != generation || round.current_responder != seat {
                return;
            }
            let eliminated = eliminated_seats(inner.snapshot.as_ref());
            let seat_count = active_seat_count(&inner.metadata.seats, &self.silent_seats, &eliminated);
            let next = next_responder(&inner.metadata.seats, seat, &self.silent_seats, &eliminated);

            inner.updates.append(
                UpdateAudience::All,
                UpdateEvent::MessagePriorityExpired {
                    round_id,
                    seat,
                    message_id,
                    expires_at,
                },
            );

            let mut closed = false;
            let mut advanced = None;
            {
                let round = inner.round.as_mut().expect("round checked above");
                round.expired_seats.insert(seat);
                round.consecutive_passes += 1;
                if round.consecutive_passes >= seat_count || next.is_none() {
                    closed = true;
                } else if let Some(next) = next {
                    let new_expires = Utc::now() + self.message_timeout;
                    round.current_responder = next;
                    round.expires_at = new_expires;
                    round.generation += 1;
                    round.expired_seats.remove(&next);
                    let view = round.view();
                    advanced = Some((round.generation, next, round.last_message_id, new_expires, view));
                }
            }

            if closed {
                inner.round = None;
                inner
                    .updates
                    .append(UpdateAudience::All, UpdateEvent::MessageRoundClosed { round_id });
                action_timer = self.resume_pending_action(&mut inner, Utc::now());
            } else if let Some((generation, next, message_id, new_expires, view)) = advanced {
                timer = Some((round_id, generation, next, message_id, new_expires));
                inner
                    .updates
                    .append(UpdateAudience::Seat(next), UpdateEvent::MessagePriority(view));
            }
            cursor = inner.updates.latest();
        }

        self.update_notify.send_replace(cursor);
        if let Some((round_id, generation, responder, message_id, expires_at)) = timer {
            self.schedule_message_timer(round_id, generation, responder, message_id, expires_at);
        }
        if let Some((action_id, action_seat, expires_at)) = action_timer {
            self.schedule_action_timer(action_id, action_seat, expires_at);
        }
    }

    pub fn subscribe_updates(self: &Arc<Self>, seat: SeatId, after: Option<UpdateCursor>) -> GameResult<UpdateStream> {
        let watch_rx = self.update_notify.subscribe();
        let (bootstrap, scan_cursor) = {
            let inner = self.state.lock();
            if !inner.metadata.seats.iter().any(|entry| entry.seat == seat) {
                return Err(CoreError::WrongTokenScope.into());
            }
            let latest = inner.updates.latest();
            let metadata = inner.metadata.clone();
            let status = metadata.status;
            // Cursors from before a resume/restart belong to a different epoch
            // (or are ahead of the fresh log); resync those clients from the
            // current pending state.
            let after = after.filter(|cursor| inner.updates.is_current_epoch(*cursor) && cursor.raw() <= latest.raw());
            match after {
                None => {
                    let mut events = Vec::new();
                    let eliminated = eliminated_seats(inner.snapshot.as_ref());
                    if !eliminated.contains(&seat) {
                        if let Some(pending) = inner.pending.as_ref().filter(|pending| pending.action.seat == seat) {
                            events.push(UpdateEvent::GameActionPending(pending.action.clone()));
                        }
                        if let Some(round) = inner.round.as_ref().filter(|round| round.current_responder == seat) {
                            events.push(UpdateEvent::MessagePriority(round.view()));
                        }
                    }
                    let batch = UpdateBatch {
                        cursor: latest,
                        events,
                        metadata,
                        status,
                    };
                    (Some(batch), latest)
                }
                Some(cursor) => {
                    let (events, latest) = inner.updates.events_after(cursor, seat);
                    let batch = if events.is_empty() {
                        None
                    } else {
                        Some(UpdateBatch {
                            cursor: latest,
                            events,
                            metadata,
                            status,
                        })
                    };
                    let scan = if latest.raw() > cursor.raw() { latest } else { cursor };
                    (batch, scan)
                }
            }
        };

        Ok(UpdateStream {
            game: self.clone(),
            seat,
            cursor: scan_cursor,
            bootstrap,
            watch_rx,
        })
    }

    pub fn attach_engine(self: &Arc<Self>, mut session: EngineSession) {
        let stop = session.stop_flag();
        *self.engine_stop.lock() = Some(stop);
        let game = self.clone();
        tokio::spawn(async move {
            game.run_engine(&mut session).await;
        });
    }

    async fn run_engine(self: &Arc<Self>, session: &mut EngineSession) {
        loop {
            let Some(event) = session.next_event().await else {
                self.fail("engine session closed unexpectedly".to_owned()).await;
                return;
            };
            match event {
                EngineEvent::Events { events } => {
                    if let Err(error) = self.record_engine_events(events).await {
                        self.fail(error.to_string()).await;
                        return;
                    }
                }
                EngineEvent::ReplayProgress { replayed, total } => {
                    if let Some(callback) = &self.replay_progress {
                        callback(replayed, total);
                    }
                }
                EngineEvent::ReplayFailed { error } => {
                    self.fail_replay(error).await;
                    return;
                }
                EngineEvent::Decision(request) => {
                    if !self.accept_decision(request).await {
                        return;
                    }
                }
                EngineEvent::TurnCompleted { turn, events } => {
                    if let Err(error) = self.record_engine_events(events).await {
                        self.fail(error.to_string()).await;
                        return;
                    }
                    self.note_turn_completed(turn).await;
                }
                EngineEvent::Finished {
                    outcome,
                    snapshot,
                    events,
                } => {
                    if let Err(error) = self.record_engine_events(events).await {
                        self.fail(error.to_string()).await;
                        return;
                    }
                    self.finish(outcome, snapshot).await;
                    return;
                }
                EngineEvent::Failed { error } => {
                    self.fail(error).await;
                    return;
                }
            }
        }
    }

    async fn accept_decision(self: &Arc<Self>, request: EngineDecisionRequest) -> bool {
        let (cursor, open_table_talk_for, metadata, action_timer) = {
            let mut inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return false;
            }
            let EngineDecisionRequest {
                action,
                snapshot,
                responder,
            } = request;
            apply_snapshot_metadata(&mut inner.metadata, &snapshot);
            inner.metadata.pending_seat = Some(action.seat);
            let open_table_talk_for = if std::mem::take(&mut inner.open_table_talk_after_action)
                && self.table_talk == TableTalkMode::SignificantEvent
            {
                snapshot.active_seat.or(Some(action.seat))
            } else {
                None
            };
            let now = Utc::now();
            let round_open = inner.round.is_some() || open_table_talk_for.is_some();
            let mut action_timer = None;
            let deadline = if self.action_timeout > Duration::zero() {
                if round_open {
                    Some(ActionDeadline::Paused(self.action_timeout))
                } else {
                    let expires_at = now + self.action_timeout;
                    action_timer = Some((action.action_id, action.seat, expires_at));
                    Some(ActionDeadline::Active(expires_at))
                }
            } else {
                None
            };
            let pending = PendingActionState::new(action, responder, deadline);
            inner.snapshot = Some(snapshot);
            inner.updates.append(
                UpdateAudience::Seat(pending.action.seat),
                UpdateEvent::GameActionPending(pending.action.clone()),
            );
            inner.pending = Some(pending);
            (
                inner.updates.latest(),
                open_table_talk_for,
                inner.metadata.clone(),
                action_timer,
            )
        };
        self.update_notify.send_replace(cursor);
        self.persist_metadata(&metadata).await;
        self.mark_ready();
        if let Some((action_id, seat, expires_at)) = action_timer {
            self.schedule_action_timer(action_id, seat, expires_at);
        }
        if let Some(seat) = open_table_talk_for
            && !self
                .open_message_round(Some(seat), MessageRoundTrigger::SignificantEvent)
                .await
            && self.action_timeout > Duration::zero()
        {
            // The optional talk window could not open (for example, only one
            // active seat remains), so restart the action deadline.
            let (cursor, action_timer) = {
                let mut inner = self.state.lock();
                let action_timer = self.resume_pending_action(&mut inner, Utc::now());
                (inner.updates.latest(), action_timer)
            };
            self.update_notify.send_replace(cursor);
            if let Some((action_id, action_seat, expires_at)) = action_timer {
                self.schedule_action_timer(action_id, action_seat, expires_at);
            }
        }
        true
    }

    /// Table-talk windows pause pending action deadlines instead of burning
    /// another seat's clock while everyone argues.
    fn pause_pending_action(&self, inner: &mut GameInner, now: DateTime<Utc>) {
        let Some(pending) = inner.pending.as_mut() else {
            return;
        };
        if !pending.pause(now) {
            return;
        }
        let action = pending.action.clone();
        inner
            .updates
            .append(UpdateAudience::Seat(action.seat), UpdateEvent::GameActionPending(action));
    }

    fn resume_pending_action(&self, inner: &mut GameInner, now: DateTime<Utc>) -> Option<(GameActionId, SeatId, DateTime<Utc>)> {
        let pending = inner.pending.as_mut()?;
        let expires_at = pending.resume(now)?;
        let action = pending.action.clone();
        let timer = (action.action_id, action.seat, expires_at);
        inner
            .updates
            .append(UpdateAudience::Seat(action.seat), UpdateEvent::GameActionPending(action));
        Some(timer)
    }

    fn schedule_action_timer(self: &Arc<Self>, action_id: GameActionId, seat: SeatId, expires_at: DateTime<Utc>) {
        let game = self.clone();
        tokio::spawn(async move {
            let wait = (expires_at - Utc::now()).to_std().unwrap_or(std::time::Duration::ZERO);
            tokio::time::sleep(wait).await;
            game.expire_pending_action(action_id, seat, expires_at).await;
        });
    }

    async fn expire_pending_action(self: &Arc<Self>, action_id: GameActionId, seat: SeatId, expires_at: DateTime<Utc>) {
        let payload = {
            let inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return;
            }
            let Some(pending) = inner.pending.as_ref() else {
                return;
            };
            if pending.action.action_id != action_id
                || pending.action.seat != seat
                || pending.action.expires_at != Some(expires_at)
            {
                return;
            }
            pending.action.default_submission()
        };
        match self.submit_game_action(seat, action_id, payload).await {
            Ok(_) => {}
            Err(GameError::Core(CoreError::NoPendingGameAction))
            | Err(GameError::Core(CoreError::StaleGameAction(_)))
            | Err(GameError::Core(CoreError::GameFinished)) => {}
            Err(error) => {
                let message = format!("timed-out action auto-resolution failed: {error}");
                self.fail(message).await;
            }
        }
    }

    async fn note_turn_completed(self: &Arc<Self>, turn: u32) {
        let (open_for, metadata) = {
            let mut inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return;
            }
            let seat_count = inner.metadata.seats.len();
            let position = turn_position(turn, seat_count);
            inner.metadata.round = position.round;
            inner.metadata.turn = position.turn;
            inner.metadata.updated_at = Utc::now();

            let open_for = if seat_count == 0 {
                None
            } else {
                let next_active = Some(SeatId::from_index(turn as usize % seat_count));
                match self.table_talk {
                    TableTalkMode::Off | TableTalkMode::SignificantEvent => None,
                    TableTalkMode::TurnStart => next_active.map(|seat| (seat, MessageRoundTrigger::TurnStart)),
                    TableTalkMode::RoundBoundary => {
                        let next = turn_position(turn + 1, seat_count);
                        if next.turn == 1 && next.round > 1 {
                            next_active.map(|seat| (seat, MessageRoundTrigger::RoundBoundary))
                        } else {
                            None
                        }
                    }
                }
            };
            (open_for, inner.metadata.clone())
        };
        self.persist_metadata(&metadata).await;
        if let Some((seat, trigger)) = open_for {
            self.open_message_round(Some(seat), trigger).await;
        }
    }

    async fn record_engine_events(&self, events: Vec<RawGameEvent>) -> GameResult<()> {
        let now = Utc::now();
        let (phase, seat_count) = {
            let inner = self.state.lock();
            let phase = if inner.metadata.phase.is_empty() {
                None
            } else {
                Some(inner.metadata.phase.clone())
            };
            (phase, inner.metadata.seats.len())
        };
        for event in events {
            let visibility = match event.kind.as_str() {
                "Draw" | "CardsDrawn" => event.actor.map(EventVisibility::Seat).unwrap_or(EventVisibility::FullOnly),
                _ => EventVisibility::Public,
            };
            let position = turn_position(event.turn, seat_count);
            let payload = HistoryPayload::Game(GameHistoryEvent {
                round: position.round,
                turn: position.turn,
                phase: phase.clone(),
                kind: event.kind,
                actor: event.actor,
                object: event.object,
                source: event.source,
                summary: event.summary,
                amount: event.amount,
                life: event.life,
            });
            self.timeline
                .append(self.id, NewHistoryEvent::new(now, visibility, payload))
                .await
                .map_err(GameError::Core)?;
        }
        Ok(())
    }

    async fn finish(&self, outcome: EngineOutcome, final_snapshot: EngineSnapshot) {
        let (cursor, metadata) = {
            let mut inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return;
            }
            apply_snapshot_metadata(&mut inner.metadata, &final_snapshot);
            inner.snapshot = Some(final_snapshot);
            inner.pending = None;
            inner.metadata.pending_seat = None;
            inner.metadata.status = if outcome.error.is_some() {
                GameStatus::Aborted
            } else {
                GameStatus::Finished
            };
            inner.metadata.outcome = outcome.outcome.clone();
            inner.metadata.error = outcome.error.clone();
            inner.metadata.updated_at = Utc::now();
            if let Some(round) = inner.round.take() {
                inner.updates.append(
                    UpdateAudience::All,
                    UpdateEvent::MessageRoundClosed {
                        round_id: round.round_id,
                    },
                );
            }
            inner.updates.append(
                UpdateAudience::All,
                UpdateEvent::GameFinished {
                    outcome: outcome.outcome,
                    error: outcome.error,
                },
            );
            (inner.updates.latest(), inner.metadata.clone())
        };
        self.update_notify.send_replace(cursor);
        self.persist_metadata(&metadata).await;
        self.mark_ready();
    }

    async fn fail(&self, error: String) {
        let (cursor, metadata) = {
            let mut inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return;
            }
            inner.metadata.status = GameStatus::Aborted;
            inner.metadata.outcome = None;
            inner.metadata.error = Some(error.clone());
            inner.metadata.pending_seat = None;
            inner.metadata.updated_at = Utc::now();
            inner.pending = None;
            if let Some(round) = inner.round.take() {
                inner.updates.append(
                    UpdateAudience::All,
                    UpdateEvent::MessageRoundClosed {
                        round_id: round.round_id,
                    },
                );
            }
            inner.updates.append(
                UpdateAudience::All,
                UpdateEvent::GameFinished {
                    outcome: None,
                    error: Some(error),
                },
            );
            (inner.updates.latest(), inner.metadata.clone())
        };
        self.update_notify.send_replace(cursor);
        self.persist_metadata(&metadata).await;
        self.mark_ready();
    }

    async fn fail_replay(&self, error: MtgError) {
        let (cursor, metadata) = {
            let mut inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return;
            }
            inner.metadata.status = GameStatus::Aborted;
            inner.metadata.outcome = None;
            inner.metadata.error = Some(error.to_string());
            inner.metadata.pending_seat = None;
            inner.metadata.updated_at = Utc::now();
            inner.pending = None;
            inner.replay_failure = Some(error);
            if let Some(round) = inner.round.take() {
                inner.updates.append(
                    UpdateAudience::All,
                    UpdateEvent::MessageRoundClosed {
                        round_id: round.round_id,
                    },
                );
            }
            let error = inner.metadata.error.clone();
            inner
                .updates
                .append(UpdateAudience::All, UpdateEvent::GameFinished { outcome: None, error });
            (inner.updates.latest(), inner.metadata.clone())
        };
        self.update_notify.send_replace(cursor);
        // A divergent log is deterministic, so persist the terminal aborted state
        // instead of leaving a record that always looks resumable.
        self.persist_metadata(&metadata).await;
        self.mark_ready();
    }

    pub async fn admin_end_game(self: &Arc<Self>) -> GameResult<()> {
        if let Some(flag) = self.engine_stop.lock().clone() {
            flag.store(true, Ordering::SeqCst);
        }
        let (cursor, metadata) = {
            let mut inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return Err(CoreError::GameFinished.into());
            }
            let error = "ended by admin".to_owned();
            inner.metadata.status = GameStatus::Aborted;
            inner.metadata.outcome = None;
            inner.metadata.error = Some(error.clone());
            inner.metadata.pending_seat = None;
            inner.metadata.updated_at = Utc::now();
            inner.pending = None;
            if let Some(round) = inner.round.take() {
                inner.updates.append(
                    UpdateAudience::All,
                    UpdateEvent::MessageRoundClosed {
                        round_id: round.round_id,
                    },
                );
            }
            inner.updates.append(
                UpdateAudience::All,
                UpdateEvent::GameFinished {
                    outcome: None,
                    error: Some(error),
                },
            );
            (inner.updates.latest(), inner.metadata.clone())
        };
        self.update_notify.send_replace(cursor);
        self.persist_metadata(&metadata).await;
        self.mark_ready();
        Ok(())
    }

    pub async fn admin_clear_message_round(self: &Arc<Self>) -> GameResult<Option<MessageRoundId>> {
        let _message_guard = self.message_lock.lock().await;
        let now = Utc::now();
        let (cursor, cleared, action_timer) = {
            let mut inner = self.state.lock();
            if inner.metadata.status.is_terminal() {
                return Err(CoreError::GameFinished.into());
            }
            let Some(round) = inner.round.take() else {
                return Ok(None);
            };
            inner.updates.append(
                UpdateAudience::All,
                UpdateEvent::MessageRoundClosed {
                    round_id: round.round_id,
                },
            );
            let action_timer = self.resume_pending_action(&mut inner, now);
            (inner.updates.latest(), Some(round.round_id), action_timer)
        };
        self.update_notify.send_replace(cursor);
        if let Some((action_id, action_seat, expires_at)) = action_timer {
            self.schedule_action_timer(action_id, action_seat, expires_at);
        }
        Ok(cleared)
    }

    pub fn shutdown(&self) {
        if let Some(flag) = self.engine_stop.lock().clone() {
            flag.store(true, Ordering::SeqCst);
        }
        let mut inner = self.state.lock();
        if !inner.metadata.status.is_terminal() {
            // Keep the persisted record Running: the game is resumable from
            // the action log after a server restart.
            inner.metadata.status = GameStatus::Aborted;
            inner.metadata.error = Some("server shutdown".to_owned());
            inner.metadata.pending_seat = None;
            inner.pending = None;
            inner.round = None;
            inner.metadata.updated_at = Utc::now();
        }
    }
}

pub struct UpdateStream {
    game: Arc<Game>,
    seat: SeatId,
    cursor: UpdateCursor,
    bootstrap: Option<UpdateBatch>,
    watch_rx: watch::Receiver<UpdateCursor>,
}

impl UpdateStream {
    pub async fn next(&mut self) -> Option<UpdateBatch> {
        if let Some(batch) = self.bootstrap.take() {
            self.cursor = batch.cursor;
            return Some(batch);
        }
        loop {
            if let Some(batch) = self.poll_batch() {
                return Some(batch);
            }
            if self.watch_rx.changed().await.is_err() {
                return None;
            }
        }
    }

    pub fn try_next(&mut self) -> Option<UpdateBatch> {
        if let Some(batch) = self.bootstrap.take() {
            self.cursor = batch.cursor;
            return Some(batch);
        }
        self.poll_batch()
    }

    fn poll_batch(&mut self) -> Option<UpdateBatch> {
        let inner = self.game.state.lock();
        let (events, latest) = inner.updates.events_after(self.cursor, self.seat);
        if events.is_empty() {
            if latest.raw() > self.cursor.raw() {
                self.cursor = latest;
            }
            return None;
        }
        let metadata = inner.metadata.clone();
        let status = metadata.status;
        self.cursor = latest;
        Some(UpdateBatch {
            cursor: latest,
            events,
            metadata,
            status,
        })
    }
}

fn apply_snapshot_metadata(metadata: &mut GameMetadata, snapshot: &EngineSnapshot) {
    metadata.round = snapshot.round;
    metadata.turn = snapshot.turn;
    metadata.phase = snapshot.phase.clone();
    metadata.step = snapshot.step.clone();
    metadata.active_seat = snapshot.active_seat;
    metadata.priority_seat = snapshot.priority_seat;
    metadata.updated_at = Utc::now();
}

fn eliminated_seats(snapshot: Option<&EngineSnapshot>) -> BTreeSet<SeatId> {
    snapshot
        .map(|snapshot| {
            snapshot
                .players
                .iter()
                .filter(|player| player.public.eliminated)
                .map(|player| player.public.seat)
                .collect()
        })
        .unwrap_or_default()
}

fn active_seat_count(seats: &[SeatMetadata], silent: &BTreeSet<SeatId>, eliminated: &BTreeSet<SeatId>) -> usize {
    seats
        .iter()
        .filter(|entry| !silent.contains(&entry.seat) && !eliminated.contains(&entry.seat))
        .count()
        .max(1)
}

fn next_responder(
    seats: &[SeatMetadata],
    after: SeatId,
    silent: &BTreeSet<SeatId>,
    eliminated: &BTreeSet<SeatId>,
) -> Option<SeatId> {
    let start = seats
        .iter()
        .position(|entry| entry.seat == after)
        .unwrap_or(seats.len().saturating_sub(1));
    (1..=seats.len())
        .map(|offset| seats[(start + offset) % seats.len()].seat)
        .find(|seat| !silent.contains(seat) && !eliminated.contains(seat))
}

fn first_responder(
    seats: &[SeatMetadata],
    preferred: Option<SeatId>,
    silent: &BTreeSet<SeatId>,
    eliminated: &BTreeSet<SeatId>,
) -> Option<SeatId> {
    let start = preferred
        .and_then(|seat| seats.iter().position(|entry| entry.seat == seat))
        .unwrap_or(0);
    (0..seats.len())
        .map(|offset| seats[(start + offset) % seats.len()].seat)
        .find(|seat| !silent.contains(seat) && !eliminated.contains(seat))
}
