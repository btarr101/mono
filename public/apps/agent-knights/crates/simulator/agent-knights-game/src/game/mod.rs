use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use agent_knights_core::{
    CommittedGameAction, CoreError, FullGameState, GameActionId, GameActionPayload, GameActionsView, GameHistoryEvent, GameId,
    GameMessage, GameMetadata, GameStateView, GameStatus, GameStore, GameTerminal, GameTimeline, HistoryPage,
    HistoryPageRequest,
    HistoryPayload, MessageId, MessagePage, MessagePageRequest, MessageRoundId, MessageRoundTrigger, MessageRoundView,
    MessageStore, NarrationSettings, NewHistoryEvent, PendingGameAction, PriorityPromptPolicy, SeatAgentSettings, SeatGameState, SeatId,
    SeatMetadata, SeatToken, SimulatorRevision, SubmissionOutcome, TableTalkMode, Token, TokenClaims, TokenRole, TokenSigner,
    UpdateBatch, UpdateCursor, UpdateEvent, ViewerRole, turn_position,
};
use agent_knights_mtg::{
    DecisionVerdict, EngineDecisionRequest, EngineEvent, EngineOutcome, EngineSession, EngineSnapshot, MtgError, RawGameEvent,
};
use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;
use tokio::{
    sync::{Mutex as AsyncMutex, watch},
    task::JoinHandle,
};

use crate::{
    error::{GameError, GameResult},
    playback::{frame_from_snapshot, track_from_frames, PlaybackFrame, PlaybackTrack},
    state_view::{empty_public_state, full_state, public_state, public_state_for_seat, seat_state},
    updates::{UpdateAudience, UpdateLog},
};

mod message_round;
mod pending;

use message_round::{ActiveMessageRound, MessageTimer, RoundAdvance, RoundTransition};
use pending::{ActionDeadline, ActionTimer, PendingActionState};

pub type ReplayProgressCallback = Arc<dyn Fn(usize, usize) + Send + Sync>;

pub struct GameConfig {
    pub id: GameId,
    pub token_signer: TokenSigner,
    pub timeline: Arc<dyn GameTimeline>,
    pub game_store: Option<Arc<dyn GameStore>>,
    pub message_store: Option<Arc<dyn MessageStore>>,
    pub metadata: GameMetadata,
    pub seed: u64,
    pub settings: GameRuntimeSettings,
    pub silent_seats: BTreeSet<SeatId>,
    pub simulator_revision: SimulatorRevision,
    pub priority_prompt_policy: PriorityPromptPolicy,
    pub replay_progress: Option<ReplayProgressCallback>,
}

/// Settings an admin can adjust while a game is running. TTS overrides inside
/// `tts` fall back to the server defaults when unset.
#[derive(Clone, Debug, PartialEq)]
pub struct GameRuntimeSettings {
    pub table_talk: TableTalkMode,
    pub message_timeout: Duration,
    pub action_timeout: Duration,
    pub tts: NarrationSettings,
    /// One entry per seat: external client vs. server-managed integrated agent,
    /// plus the optional startup prompt.
    pub seat_agents: Vec<SeatAgentSettings>,
}

impl Default for GameRuntimeSettings {
    fn default() -> Self {
        Self {
            table_talk: TableTalkMode::Off,
            message_timeout: Duration::zero(),
            action_timeout: Duration::zero(),
            tts: NarrationSettings::default(),
            seat_agents: Vec::new(),
        }
    }
}

/// Partial update for [`GameRuntimeSettings`].
#[derive(Clone, Debug, Default)]
pub struct GameSettingsPatch {
    pub table_talk: Option<TableTalkMode>,
    pub message_timeout: Option<Duration>,
    pub action_timeout: Option<Duration>,
    /// Replaces the whole per-game narration configuration when present.
    pub tts: Option<NarrationSettings>,
    /// Replaces all per-seat agent settings when present (one entry per seat).
    pub seat_agents: Option<Vec<SeatAgentSettings>>,
}

impl GameSettingsPatch {
    fn apply(self, mut settings: GameRuntimeSettings) -> GameResult<GameRuntimeSettings> {
        if let Some(table_talk) = self.table_talk {
            settings.table_talk = table_talk;
        }
        if let Some(message_timeout) = self.message_timeout {
            if message_timeout <= Duration::zero() {
                return Err(CoreError::InvalidGameSetup {
                    reason: "message_timeout must be positive".to_owned(),
                }
                .into());
            }
            settings.message_timeout = message_timeout;
        }
        if let Some(action_timeout) = self.action_timeout {
            if action_timeout < Duration::zero() {
                return Err(CoreError::InvalidGameSetup {
                    reason: "action_timeout must not be negative".to_owned(),
                }
                .into());
            }
            settings.action_timeout = action_timeout;
        }
        if let Some(tts) = self.tts {
            settings.tts = tts.normalized()?;
        }
        if let Some(seat_agents) = self.seat_agents {
            if seat_agents.len() != settings.seat_agents.len() {
                return Err(CoreError::InvalidGameSetup {
                    reason: format!(
                        "seat_agents must have one entry per seat ({}), got {}",
                        settings.seat_agents.len(),
                        seat_agents.len()
                    ),
                }
                .into());
            }
            let mut normalized = Vec::with_capacity(seat_agents.len());
            for agent in seat_agents {
                normalized.push(agent.normalized()?);
            }
            settings.seat_agents = normalized;
        }
        Ok(settings)
    }
}

pub struct Game {
    pub id: GameId,
    token_signer: TokenSigner,
    timeline: Arc<dyn GameTimeline>,
    game_store: Option<Arc<dyn GameStore>>,
    message_store: Option<Arc<dyn MessageStore>>,
    state: Mutex<GameInner>,
    submit_lock: AsyncMutex<()>,
    settings_lock: AsyncMutex<()>,
    update_notify: watch::Sender<UpdateCursor>,
    resume_ready: watch::Sender<bool>,
    engine_stop: Mutex<Option<Arc<AtomicBool>>>,
    silent_seats: BTreeSet<SeatId>,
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
    settings: GameRuntimeSettings,
    open_table_talk_after_action: bool,
    replay_failure: Option<MtgError>,
    message_timer: Option<JoinHandle<()>>,
    action_timer: Option<JoinHandle<()>>,
    recent_committed_actions: HashMap<SeatId, VecDeque<CommittedActionMemo>>,
    /// Live-recorded public-state frames for games created fresh (not resumed
    /// from a replayed log); served directly as the live playback track.
    playback_frames: Vec<PlaybackFrame>,
    playback_from_start: bool,
}

/// A recent successful submission, so a client retrying after a dropped
/// response gets its success back instead of a stale-action error.
struct CommittedActionMemo {
    action_id: GameActionId,
    payload: GameActionPayload,
}

const RECENT_COMMITTED_ACTION_LIMIT: usize = 32;

impl GameInner {
    fn pending_view(&self) -> Option<PendingGameAction> { self.pending.as_ref().map(PendingActionState::view) }

    fn remember_committed_action(&mut self, seat: SeatId, action_id: GameActionId, payload: GameActionPayload) {
        let memos = self.recent_committed_actions.entry(seat).or_default();
        memos.push_back(CommittedActionMemo { action_id, payload });
        if memos.len() > RECENT_COMMITTED_ACTION_LIMIT {
            memos.pop_front();
        }
    }

    fn has_committed_action(&self, seat: SeatId, action_id: GameActionId, payload: &GameActionPayload) -> bool {
        self.recent_committed_actions.get(&seat).is_some_and(|memos| {
            memos
                .iter()
                .any(|memo| memo.action_id == action_id && memo.payload == *payload)
        })
    }
}

enum TerminalState {
    Finished {
        outcome: EngineOutcome,
        snapshot: EngineSnapshot,
    },
    Aborted {
        error: String,
        replay_failure: Option<MtgError>,
    },
}

impl Game {
    pub fn new(config: GameConfig) -> Self {
        let GameConfig {
            id,
            token_signer,
            timeline,
            game_store,
            message_store,
            metadata,
            seed,
            settings,
            silent_seats,
            simulator_revision,
            priority_prompt_policy,
            replay_progress,
        } = config;
        let (update_notify, _) = watch::channel(UpdateCursor::from_raw(0));
        let (resume_ready, _) = watch::channel(false);
        let playback_from_start = replay_progress.is_none();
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
                settings,
                open_table_talk_after_action: false,
                replay_failure: None,
                message_timer: None,
                action_timer: None,
                recent_committed_actions: HashMap::new(),
                playback_frames: Vec::new(),
                playback_from_start,
            }),
            submit_lock: AsyncMutex::new(()),
            settings_lock: AsyncMutex::new(()),
            update_notify,
            resume_ready,
            engine_stop: Mutex::new(None),
            silent_seats,
            simulator_revision,
            priority_prompt_policy,
            replay_progress,
        }
    }

    pub fn runtime_settings(&self) -> GameRuntimeSettings { self.state.lock().settings.clone() }

    pub fn tts_enabled(&self) -> bool { self.state.lock().settings.tts.is_enabled() }

    /// Apply an admin settings patch to a running game and persist it into the
    /// stored setup so resume and detail views see the same values.
    pub async fn admin_update_settings(&self, patch: GameSettingsPatch) -> GameResult<GameRuntimeSettings> {
        let _guard = self.settings_lock.lock().await;
        let settings = {
            let inner = self.state.lock();
            if inner.metadata.is_terminal() {
                return Err(CoreError::GameFinished.into());
            }
            patch.apply(inner.settings.clone())?
        };
        self.persist_runtime_settings(&settings).await?;
        let mut inner = self.state.lock();
        if inner.metadata.is_terminal() {
            return Err(CoreError::GameFinished.into());
        }
        inner.settings = settings.clone();
        Ok(settings)
    }

    async fn persist_runtime_settings(&self, settings: &GameRuntimeSettings) -> GameResult<()> {
        let Some(store) = &self.game_store else {
            return Ok(());
        };
        let Some(mut setup) = store.game_record(self.id).await?.map(|record| record.setup) else {
            return Ok(());
        };
        setup.table_talk = Some(settings.table_talk);
        setup.message_timeout = Some(settings.message_timeout);
        setup.action_timeout = Some(settings.action_timeout);
        setup.tts = Some(settings.tts.clone());
        for (seat, agent) in setup.seats.iter_mut().zip(&settings.seat_agents) {
            seat.agent = agent.clone();
        }
        store.update_game_setup(self.id, &setup).await?;
        Ok(())
    }

    pub async fn seed_greetings(&self, greetings: &[String]) -> GameResult<()> {
        let messages = {
            let inner = self.state.lock();
            let now = Utc::now();
            let mut message_id = next_message_id(&inner.messages);
            let mut messages = Vec::new();
            for (index, seat) in inner.metadata.seats.iter().enumerate() {
                let Some(text) = greetings.get(index).map(|text| text.trim()).filter(|text| !text.is_empty()) else {
                    continue;
                };
                messages.push(GameMessage {
                    message_id,
                    game_id: self.id,
                    seat: seat.seat,
                    player_name: seat.player_name.clone(),
                    text: text.to_owned(),
                    round: inner.metadata.round,
                    turn: inner.metadata.turn,
                    phase: None,
                    created_at: now,
                });
                message_id = MessageId::from_raw(message_id.raw() + 1);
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
                let posted = Arc::new(message);
                inner.messages.push((*posted).clone());
                inner.updates.append(UpdateAudience::All, UpdateEvent::MessagePosted(posted));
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

    pub fn seat_from_claims(&self, claims: TokenClaims) -> GameResult<SeatId> {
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

    pub fn verify_seat_token(&self, token: &SeatToken) -> GameResult<SeatId> {
        let claims = self.verify_token(token.as_token())?;
        self.seat_from_claims(claims)
    }

    pub fn public_state_view(&self) -> GameStateView {
        let inner = self.state.lock();
        GameStateView::Public(self.build_public_state(&inner, None))
    }

    /// Live playback track for a game recorded from its start. Returns `None`
    /// for resumed games, whose full history is rebuilt from the action log.
    pub fn playback_track(&self) -> Option<PlaybackTrack> {
        let inner = self.state.lock();
        if !inner.playback_from_start {
            return None;
        }
        let total_actions = u32::try_from(inner.playback_frames.len()).unwrap_or(u32::MAX);
        Some(track_from_frames(
            self.id,
            inner.playback_frames.clone(),
            inner.messages.clone(),
            total_actions,
        ))
    }

    pub fn seat_state_view(&self, seat: SeatId) -> GameStateView {
        let inner = self.state.lock();
        let pending = if inner.round.is_none() { inner.pending_view() } else { None };
        let state = match &inner.snapshot {
            Some(snapshot) => seat_state(self.id, inner.metadata.status(), snapshot, seat, pending.as_ref()),
            None => SeatGameState {
                seat,
                public: self.build_public_state(&inner, Some(seat)),
                hand: Arc::from([]),
                pending_game_action: pending.filter(|action| action.seat == seat),
            },
        };
        GameStateView::Seat(state)
    }

    pub fn full_state_view(&self) -> GameStateView {
        let inner = self.state.lock();
        let pending = if inner.round.is_none() { inner.pending_view() } else { None };
        let state = match &inner.snapshot {
            Some(snapshot) => full_state(self.id, inner.metadata.status(), snapshot, pending.as_ref(), Some(inner.seed)),
            None => FullGameState {
                public: self.build_public_state(&inner, None),
                hidden: Vec::new(),
                pending_game_action: pending,
                seed: Some(inner.seed),
            },
        };
        GameStateView::Full(state)
    }

    fn build_public_state(&self, inner: &GameInner, seat: Option<SeatId>) -> agent_knights_core::PublicGameState {
        if let Some(snapshot) = &inner.snapshot {
            match seat {
                Some(seat) => public_state_for_seat(self.id, inner.metadata.status(), snapshot, seat),
                None => public_state(self.id, inner.metadata.status(), snapshot),
            }
        } else {
            empty_public_state(
                self.id,
                inner.metadata.status(),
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

    pub fn message_by_id(&self, message_id: MessageId) -> GameResult<Option<GameMessage>> {
        let inner = self.state.lock();
        Ok(inner.messages.iter().find(|message| message.message_id == message_id).cloned())
    }

    pub fn messages_page(&self, page: &MessagePageRequest) -> GameResult<MessagePage> {
        let page = page.validated()?;
        let inner = self.state.lock();
        let round = inner.round.as_ref().map(ActiveMessageRound::view);
        match page {
            MessagePageRequest::After { after, limit } => {
                let mut messages: Vec<GameMessage> = inner
                    .messages
                    .iter()
                    .filter(|message| after.map_or(true, |after| message.message_id.raw() > after.raw()))
                    .cloned()
                    .collect();
                let has_more = messages.len() > limit;
                messages.truncate(limit);
                let next = if has_more {
                    messages.last().map(|message| message.message_id)
                } else {
                    None
                };
                Ok(MessagePage { messages, next, round })
            }
            MessagePageRequest::Latest { limit } => {
                // `inner.messages` is append-only (and restored sorted), so
                // slicing the tail yields the newest messages in id order.
                let start = inner.messages.len().saturating_sub(limit);
                let messages = inner.messages[start..].to_vec();
                Ok(MessagePage {
                    messages,
                    next: None,
                    round,
                })
            }
        }
    }

    pub fn get_game_actions(&self, seat: SeatId) -> GameActionsView {
        let inner = self.state.lock();
        if let Some(terminal) = &inner.metadata.terminal {
            return GameActionsView::Terminal(terminal.clone());
        }
        let eliminated = eliminated_seats(inner.snapshot.as_ref());
        if eliminated.contains(&seat) {
            return GameActionsView::Eliminated;
        }
        // An open table-talk window gates game actions: nobody is offered a
        // pending action until the round closes, even if the engine already
        // produced the next decision.
        if let Some(round) = inner.round.as_ref() {
            return if round.current_responder() == seat {
                GameActionsView::MessagePending(round.view())
            } else {
                GameActionsView::Waiting
            };
        }
        match inner.pending.as_ref() {
            Some(pending) if pending.seat() == seat => GameActionsView::Pending(pending.view()),
            Some(_) | None => GameActionsView::Waiting,
        }
    }

    fn verified_pending(inner: &GameInner, seat: SeatId, action_id: GameActionId) -> GameResult<&PendingActionState> {
        if inner.metadata.is_terminal() {
            return Err(CoreError::GameFinished.into());
        }
        let pending = inner.pending.as_ref().ok_or(CoreError::NoPendingGameAction)?;
        pending.verify(seat, action_id)?;
        Ok(pending)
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
            if inner.has_committed_action(seat, action_id, &payload) {
                return Ok(SubmissionOutcome { action_id, seat });
            }
            if inner.round.is_some() {
                return Err(CoreError::TableTalkInProgress.into());
            }
            let pending = Self::verified_pending(&inner, seat, action_id)?;
            let accepted = pending.action().parse_submission(payload)?;
            let payload_for_commit = accepted.payload().clone();
            (pending.responder(), accepted, payload_for_commit)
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
            DecisionVerdict::Accepted => match self.commit_accepted_action(seat, action_id, payload_for_commit).await {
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
        payload: GameActionPayload,
    ) -> GameResult<GameMetadata> {
        {
            let inner = self.state.lock();
            Self::verified_pending(&inner, seat, action_id)?;
        }

        let committed = CommittedGameAction {
            game_id: self.id,
            action_id,
            seat,
            payload,
            committed_at: Utc::now(),
            simulator_revision: Some(self.simulator_revision),
            priority_prompt_policy: Some(self.priority_prompt_policy),
        };
        if let Some(store) = &self.game_store {
            store.append_game_action(&committed).await.map_err(GameError::Core)?;
        }

        let mut inner = self.state.lock();
        let significant = {
            let pending = Self::verified_pending(&inner, seat, action_id)?;
            pending.action().submission_is_significant(&committed.payload)
        };
        if significant && inner.settings.table_talk == TableTalkMode::SignificantEvent {
            inner.open_table_talk_after_action = true;
        }
        inner.remember_committed_action(seat, action_id, committed.payload);
        inner.pending.take();
        Self::abort_action_timer(&mut inner);
        inner.metadata.pending_seat = None;
        inner.metadata.updated_at = Utc::now();
        Ok(inner.metadata.clone())
    }

    pub async fn send_message(self: &Arc<Self>, seat: SeatId, text: String) -> GameResult<GameMessage> {
        let now = Utc::now();
        let (created, cursor) = {
            let mut inner = self.state.lock();
            if inner.metadata.is_terminal() {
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
            if !sender_eliminated {
                if let Some(round) = &inner.round {
                    if round.is_expired(seat) {
                        return Err(CoreError::MessagePriorityExpired.into());
                    }
                    if round.current_responder() != seat {
                        return Err(CoreError::NotYourMessagePriority { seat }.into());
                    }
                }
            }

            let message_id = next_message_id(&inner.messages);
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

            let posted = Arc::new(created);
            inner.messages.push((*posted).clone());
            inner
                .updates
                .append(UpdateAudience::All, UpdateEvent::MessagePosted(posted.clone()));
            if !sender_eliminated {
                match next {
                    Some(next) => {
                        let expires_at = now + inner.settings.message_timeout;
                        let advanced = inner
                            .round
                            .as_mut()
                            .map(|round| round.post_message(next, message_id, expires_at));
                        let advance = match advanced {
                            Some(advance) => advance,
                            None => {
                                let round = ActiveMessageRound::new(
                                    MessageRoundId::new(),
                                    next,
                                    message_id,
                                    expires_at,
                                    MessageRoundTrigger::Manual,
                                );
                                let advance = round.first_advance();
                                inner.round = Some(round);
                                advance
                            }
                        };
                        self.activate_message_round(&mut inner, advance);
                        self.pause_pending_action(&mut inner, now);
                    }
                    None => {
                        self.close_active_round(&mut inner, now);
                    }
                }
            }
            (posted, inner.updates.latest())
        };
        self.update_notify.send_replace(cursor);
        if let Some(store) = &self.message_store {
            if let Err(error) = store.append_message(&created).await {
                let message = format!("failed to persist message: {error}");
                self.fail(message).await;
                return Err(error.into());
            }
        }
        Ok(created.as_ref().clone())
    }

    /// Open a server-initiated table-talk window. Does nothing when a round is
    /// already open or fewer than two active seats remain.
    pub async fn open_message_round(self: &Arc<Self>, preferred_first: Option<SeatId>, trigger: MessageRoundTrigger) -> bool {
        let now = Utc::now();
        let cursor = {
            let mut inner = self.state.lock();
            if inner.metadata.is_terminal() || inner.round.is_some() {
                return false;
            }
            let eliminated = eliminated_seats(inner.snapshot.as_ref());
            if active_seat_count(&inner.metadata.seats, &self.silent_seats, &eliminated) < 2 {
                return false;
            }
            let Some(first) = first_responder(&inner.metadata.seats, preferred_first, &self.silent_seats, &eliminated) else {
                return false;
            };
            let last_message_id = inner
                .messages
                .last()
                .map(|message| message.message_id)
                .unwrap_or(MessageId::from_raw(0));
            let expires_at = now + inner.settings.message_timeout;
            let round = ActiveMessageRound::new(MessageRoundId::new(), first, last_message_id, expires_at, trigger);
            let advance = round.first_advance();
            inner.round = Some(round);
            self.pause_pending_action(&mut inner, now);
            self.activate_message_round(&mut inner, advance);
            inner.updates.latest()
        };
        self.update_notify.send_replace(cursor);
        true
    }

    pub async fn pass_message_priority(self: &Arc<Self>, seat: SeatId) -> GameResult<Option<MessageRoundView>> {
        let now = Utc::now();
        let (next_view, cursor) = {
            let mut inner = self.state.lock();
            if inner.metadata.is_terminal() {
                return Err(CoreError::GameFinished.into());
            }
            if !inner.metadata.seats.iter().any(|entry| entry.seat == seat) {
                return Err(CoreError::WrongTokenScope.into());
            }
            let eliminated = eliminated_seats(inner.snapshot.as_ref());
            let seat_count = active_seat_count(&inner.metadata.seats, &self.silent_seats, &eliminated);
            let next = next_responder(&inner.metadata.seats, seat, &self.silent_seats, &eliminated);
            let message_timeout = inner.settings.message_timeout;
            let transition = {
                let Some(round) = inner.round.as_mut() else {
                    return Err(CoreError::NotYourMessagePriority { seat }.into());
                };
                if round.is_expired(seat) {
                    return Err(CoreError::MessagePriorityExpired.into());
                }
                if round.current_responder() != seat {
                    return Err(CoreError::NotYourMessagePriority { seat }.into());
                }
                round.pass(seat_count, next, now, message_timeout)
            };
            let next_view = match &transition {
                RoundTransition::Closed => None,
                RoundTransition::Advanced(advance) => Some(advance.view.clone()),
            };
            match transition {
                RoundTransition::Closed => {
                    self.close_active_round(&mut inner, now);
                }
                RoundTransition::Advanced(advance) => {
                    self.activate_message_round(&mut inner, advance);
                }
            }
            (next_view, inner.updates.latest())
        };
        self.update_notify.send_replace(cursor);
        Ok(next_view)
    }

    fn activate_message_round(self: &Arc<Self>, inner: &mut GameInner, advance: RoundAdvance) {
        inner.updates.append(
            UpdateAudience::Seat(advance.timer.seat),
            UpdateEvent::MessagePriority(Arc::new(advance.view)),
        );
        self.schedule_message_timer_locked(inner, advance.timer);
    }

    fn close_active_round(self: &Arc<Self>, inner: &mut GameInner, now: DateTime<Utc>) {
        if let Some(round) = inner.round.take() {
            Self::abort_message_timer(inner);
            inner.updates.append(
                UpdateAudience::All,
                UpdateEvent::MessageRoundClosed {
                    round_id: round.round_id(),
                },
            );
        }
        self.resume_pending_action(inner, now);
    }

    fn schedule_message_timer_locked(self: &Arc<Self>, inner: &mut GameInner, timer: MessageTimer) {
        Self::abort_message_timer(inner);
        let game = self.clone();
        let MessageTimer {
            round_id,
            generation,
            seat,
            message_id,
            expires_at,
        } = timer;
        let wait = (expires_at - Utc::now()).to_std().unwrap_or(std::time::Duration::ZERO);
        let deadline = tokio::time::Instant::now() + wait;
        inner.message_timer = Some(tokio::spawn(async move {
            tokio::time::sleep_until(deadline).await;
            game.expire_message_priority(round_id, generation, seat, message_id, expires_at)
                .await;
        }));
    }

    fn abort_message_timer(inner: &mut GameInner) {
        if let Some(handle) = inner.message_timer.take() {
            handle.abort();
        }
    }

    async fn expire_message_priority(
        self: &Arc<Self>,
        round_id: MessageRoundId,
        generation: u64,
        seat: SeatId,
        message_id: MessageId,
        expires_at: DateTime<Utc>,
    ) {
        let now = Utc::now();
        let cursor = {
            let mut inner = self.state.lock();
            if inner.metadata.is_terminal() {
                return;
            }
            let eliminated = eliminated_seats(inner.snapshot.as_ref());
            let seat_count = active_seat_count(&inner.metadata.seats, &self.silent_seats, &eliminated);
            let next = next_responder(&inner.metadata.seats, seat, &self.silent_seats, &eliminated);
            let matches = match inner.round.as_ref() {
                Some(round) => round.matches_timer(round_id, generation, seat),
                None => false,
            };
            if !matches {
                return;
            }
            inner.updates.append(
                UpdateAudience::All,
                UpdateEvent::MessagePriorityExpired {
                    round_id,
                    seat,
                    message_id,
                    expires_at,
                },
            );
            let message_timeout = inner.settings.message_timeout;
            let transition = {
                let Some(round) = inner.round.as_mut() else {
                    return;
                };
                round.expire(seat, seat_count, next, now, message_timeout)
            };
            inner.message_timer = None;
            match transition {
                RoundTransition::Closed => {
                    self.close_active_round(&mut inner, now);
                }
                RoundTransition::Advanced(advance) => {
                    self.activate_message_round(&mut inner, advance);
                }
            }
            inner.updates.latest()
        };
        self.update_notify.send_replace(cursor);
    }

    pub fn subscribe_updates(self: &Arc<Self>, seat: SeatId, after: Option<UpdateCursor>) -> GameResult<UpdateStream> {
        let watch_rx = self.update_notify.subscribe();
        let (bootstrap, scan_cursor) = {
            let inner = self.state.lock();
            if !inner.metadata.seats.iter().any(|entry| entry.seat == seat) {
                return Err(CoreError::WrongTokenScope.into());
            }
            let latest = inner.updates.latest();
            let after = after.filter(|cursor| inner.updates.can_resume_from(*cursor));
            match after {
                None => (Some(self.bootstrap_batch(&inner, seat)), latest),
                Some(cursor) => {
                    let (events, latest) = inner.updates.events_after(cursor, seat);
                    let batch = if events.is_empty() {
                        None
                    } else {
                        Some(UpdateBatch {
                            cursor: latest,
                            events,
                            metadata: inner.metadata.clone(),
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

    fn bootstrap_events(inner: &GameInner, seat: SeatId) -> Vec<UpdateEvent> {
        let mut events = Vec::new();
        let eliminated = eliminated_seats(inner.snapshot.as_ref());
        if !eliminated.contains(&seat) {
            if let Some(round) = inner.round.as_ref() {
                if round.current_responder() == seat {
                    events.push(UpdateEvent::MessagePriority(Arc::new(round.view())));
                }
            } else if let Some(pending) = inner.pending.as_ref().filter(|pending| pending.seat() == seat) {
                events.push(UpdateEvent::GameActionPending(Arc::new(pending.view())));
            }
        }
        events
    }

    fn bootstrap_batch(&self, inner: &GameInner, seat: SeatId) -> UpdateBatch {
        let latest = inner.updates.latest();
        let metadata = inner.metadata.clone();
        UpdateBatch {
            cursor: latest,
            events: Self::bootstrap_events(inner, seat),
            metadata,
        }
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
                EngineEvent::ReplaySnapshot { .. } => {}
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
        let (cursor, open_table_talk_for, metadata) = {
            let mut inner = self.state.lock();
            if inner.metadata.is_terminal() {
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
                && inner.settings.table_talk == TableTalkMode::SignificantEvent
            {
                snapshot.active_seat.or(Some(action.seat))
            } else {
                None
            };
            let now = Utc::now();
            let round_open = inner.round.is_some() || open_table_talk_for.is_some();
            let action_timeout = inner.settings.action_timeout;
            let deadline = if action_timeout > Duration::zero() {
                if round_open {
                    Some(ActionDeadline::Paused(action_timeout))
                } else {
                    Some(ActionDeadline::Active(now + action_timeout))
                }
            } else {
                None
            };
            if inner.playback_from_start {
                let label = action
                    .prompt()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Seat {} to act", action.seat.index() + 1));
                let index = inner.playback_frames.len();
                let frame = frame_from_snapshot(
                    self.id,
                    index,
                    now,
                    label,
                    GameStatus::Running,
                    &snapshot,
                );
                inner.playback_frames.push(frame);
            }
            let pending = PendingActionState::new(action, responder, deadline);
            let view = pending.view();
            let action_seat = view.seat;
            let action_timer = pending.timer();
            inner.snapshot = Some(snapshot);
            // When table talk is open the action stays hidden (and its timer
            // paused) until the round closes, so agents cannot rush ahead of
            // the conversation.
            if !round_open {
                inner.updates.append(
                    UpdateAudience::Seat(action_seat),
                    UpdateEvent::GameActionPending(Arc::new(view)),
                );
            }
            inner.pending = Some(pending);
            if round_open {
                Self::abort_action_timer(&mut inner);
            } else {
                match action_timer {
                    Some(timer) => self.schedule_action_timer_locked(&mut inner, timer),
                    None => Self::abort_action_timer(&mut inner),
                }
            }
            (inner.updates.latest(), open_table_talk_for, inner.metadata.clone())
        };
        self.update_notify.send_replace(cursor);
        self.persist_metadata(&metadata).await;
        self.mark_ready();
        if let Some(seat) = open_table_talk_for
            && !self
                .open_message_round(Some(seat), MessageRoundTrigger::SignificantEvent)
                .await
        {
            // The optional talk window could not open (for example, only one
            // active seat remains), so reveal the pending action and restart
            // its deadline.
            let cursor = {
                let mut inner = self.state.lock();
                self.resume_pending_action(&mut inner, Utc::now());
                inner.updates.latest()
            };
            self.update_notify.send_replace(cursor);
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
        Self::abort_action_timer(inner);
        // Keep the pending action hidden while the talk window is open; it is
        // announced again when the round closes.
    }

    fn resume_pending_action(self: &Arc<Self>, inner: &mut GameInner, now: DateTime<Utc>) {
        let (action, timer) = {
            let Some(pending) = inner.pending.as_mut() else {
                return;
            };
            let timer = pending.resume(now);
            (pending.view(), timer)
        };
        inner.updates.append(
            UpdateAudience::Seat(action.seat),
            UpdateEvent::GameActionPending(Arc::new(action)),
        );
        match timer {
            Some(timer) => self.schedule_action_timer_locked(inner, timer),
            None => Self::abort_action_timer(inner),
        }
    }

    fn schedule_action_timer_locked(self: &Arc<Self>, inner: &mut GameInner, timer: ActionTimer) {
        Self::abort_action_timer(inner);
        let game = self.clone();
        let ActionTimer {
            action_id,
            seat,
            generation,
            expires_at,
        } = timer;
        let wait = (expires_at - Utc::now()).to_std().unwrap_or(std::time::Duration::ZERO);
        let deadline = tokio::time::Instant::now() + wait;
        inner.action_timer = Some(tokio::spawn(async move {
            tokio::time::sleep_until(deadline).await;
            game.expire_pending_action(action_id, seat, generation, expires_at).await;
        }));
    }

    fn abort_action_timer(inner: &mut GameInner) {
        if let Some(handle) = inner.action_timer.take() {
            handle.abort();
        }
    }

    fn clear_timers(inner: &mut GameInner) {
        Self::abort_message_timer(inner);
        Self::abort_action_timer(inner);
    }

    async fn expire_pending_action(
        self: &Arc<Self>,
        action_id: GameActionId,
        seat: SeatId,
        generation: u64,
        expires_at: DateTime<Utc>,
    ) {
        let timer = ActionTimer {
            action_id,
            seat,
            generation,
            expires_at,
        };
        let payload = {
            let mut inner = self.state.lock();
            if inner.metadata.is_terminal() {
                return;
            }
            let payload = match inner.pending.as_ref() {
                Some(pending) if pending.matches_timer(&timer) => pending.action().default_submission(),
                Some(_) | None => return,
            };
            inner.action_timer = None;
            payload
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
            if inner.metadata.is_terminal() {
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
                match inner.settings.table_talk {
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
        let pending: Vec<NewHistoryEvent> = events
            .into_iter()
            .map(|event| {
                let visibility = event.default_visibility();
                let position = turn_position(event.turn, seat_count);
                let payload = HistoryPayload::Game(GameHistoryEvent {
                    round: position.round,
                    turn: position.turn,
                    phase: phase.clone(),
                    kind: event.kind,
                    category: event.category,
                    actor: event.actor,
                    object: event.object,
                    source: event.source,
                    summary: event.summary,
                    amount: event.amount,
                    life: event.life,
                });
                NewHistoryEvent::new(now, visibility, payload)
            })
            .collect();
        if !pending.is_empty() {
            self.timeline.append_many(self.id, pending).await.map_err(GameError::Core)?;
        }
        Ok(())
    }

    fn apply_terminal(&self, terminal: TerminalState) -> Option<(UpdateCursor, GameMetadata)> {
        let mut inner = self.state.lock();
        if inner.metadata.is_terminal() {
            return None;
        }
        Self::clear_timers(&mut inner);
        let game_terminal = match terminal {
            TerminalState::Finished { outcome, snapshot } => {
                apply_snapshot_metadata(&mut inner.metadata, &snapshot);
                inner.snapshot = Some(snapshot);
                outcome
            }
            TerminalState::Aborted { error, replay_failure } => {
                if let Some(failure) = replay_failure {
                    inner.replay_failure = Some(failure);
                }
                GameTerminal::Aborted { error }
            }
        };
        inner.metadata.terminal = Some(game_terminal.clone());
        inner.metadata.pending_seat = None;
        inner.metadata.updated_at = Utc::now();
        inner.pending = None;
        if inner.playback_from_start {
            let status = inner.metadata.status();
            let label = match status {
                GameStatus::Finished => "Game finished",
                GameStatus::Aborted => "Game aborted",
                GameStatus::Running => "Current position",
            };
            if let Some(snapshot) = inner.snapshot.clone() {
                let index = inner.playback_frames.len();
                let at = inner.metadata.updated_at;
                let frame = frame_from_snapshot(self.id, index, at, label.to_owned(), status, &snapshot);
                inner.playback_frames.push(frame);
            }
        }
        if let Some(round) = inner.round.take() {
            inner.updates.append(
                UpdateAudience::All,
                UpdateEvent::MessageRoundClosed {
                    round_id: round.round_id(),
                },
            );
        }
        inner
            .updates
            .append(UpdateAudience::All, UpdateEvent::GameFinished(Arc::new(game_terminal)));
        Some((inner.updates.latest(), inner.metadata.clone()))
    }

    async fn terminate(&self, terminal: TerminalState) -> bool {
        let Some((cursor, metadata)) = self.apply_terminal(terminal) else {
            return false;
        };
        self.update_notify.send_replace(cursor);
        self.persist_metadata(&metadata).await;
        self.mark_ready();
        true
    }

    async fn finish(&self, outcome: EngineOutcome, final_snapshot: EngineSnapshot) {
        self.terminate(TerminalState::Finished {
            outcome,
            snapshot: final_snapshot,
        })
        .await;
    }

    async fn fail(&self, error: String) {
        self.terminate(TerminalState::Aborted {
            error,
            replay_failure: None,
        })
        .await;
    }

    async fn fail_replay(&self, error: MtgError) {
        // A divergent log is deterministic, so persist the terminal aborted state
        // instead of leaving a record that always looks resumable.
        self.terminate(TerminalState::Aborted {
            error: error.to_string(),
            replay_failure: Some(error),
        })
        .await;
    }

    pub async fn admin_end_game(self: &Arc<Self>) -> GameResult<()> {
        if let Some(flag) = self.engine_stop.lock().clone() {
            flag.store(true, Ordering::SeqCst);
        }
        if self
            .terminate(TerminalState::Aborted {
                error: "ended by admin".to_owned(),
                replay_failure: None,
            })
            .await
        {
            Ok(())
        } else {
            Err(CoreError::GameFinished.into())
        }
    }

    pub async fn admin_clear_message_round(self: &Arc<Self>) -> GameResult<Option<MessageRoundId>> {
        let now = Utc::now();
        let (cleared, cursor) = {
            let mut inner = self.state.lock();
            if inner.metadata.is_terminal() {
                return Err(CoreError::GameFinished.into());
            }
            let Some(round) = inner.round.take() else {
                return Ok(None);
            };
            let round_id = round.round_id();
            Self::abort_message_timer(&mut inner);
            inner
                .updates
                .append(UpdateAudience::All, UpdateEvent::MessageRoundClosed { round_id });
            self.resume_pending_action(&mut inner, now);
            (Some(round_id), inner.updates.latest())
        };
        self.update_notify.send_replace(cursor);
        Ok(cleared)
    }

    pub fn shutdown(&self) {
        if let Some(flag) = self.engine_stop.lock().clone() {
            flag.store(true, Ordering::SeqCst);
        }
        // Publish the terminal state to live clients, but skip persistence so
        // the stored record stays Running and a restart can resume it.
        if let Some((cursor, _)) = self.apply_terminal(TerminalState::Aborted {
            error: "server shutdown".to_owned(),
            replay_failure: None,
        }) {
            self.update_notify.send_replace(cursor);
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
        if !inner.updates.can_resume_from(self.cursor) {
            let batch = self.game.bootstrap_batch(&inner, self.seat);
            self.cursor = batch.cursor;
            return Some(batch);
        }
        let (events, latest) = inner.updates.events_after(self.cursor, self.seat);
        if events.is_empty() {
            if latest.raw() > self.cursor.raw() {
                self.cursor = latest;
            }
            return None;
        }
        let metadata = inner.metadata.clone();
        self.cursor = latest;
        Some(UpdateBatch {
            cursor: latest,
            events,
            metadata,
        })
    }
}

fn next_message_id(messages: &[GameMessage]) -> MessageId {
    match messages.last() {
        Some(message) => MessageId::from_raw(message.message_id.raw() + 1),
        None => MessageId::from_raw(1),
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
