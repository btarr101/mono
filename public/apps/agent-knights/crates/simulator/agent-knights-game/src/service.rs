use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

use agent_knights_core::{
    AdminToken, CommittedGameAction, CoreError, GameId, GameListPage, GameMetadata, GameRecord, GameSetup, GameStore,
    GameTerminal, GameTimeline, ListGamesRequest, MessageStore, NarrationSettings, PriorityPromptPolicy, SeatAgentSettings,
    SeatHandleToken, SeatId, SeatMetadata, SeatScope, SeatSetup, SeatToken, SimulatorRevision, SpectatorToken, TableTalkMode,
    Token, TokenClaims, TokenSigner,
    pagination::{MAX_PAGE_LIMIT, next_offset},
};
use agent_knights_mtg::{
    CardCatalog, DeckImporter, EngineDriver, EngineEvent, EngineSetup, ReplayAction, prepare_engine_setup,
    prepare_engine_setup_with_progress,
};
use chrono::{DateTime, Duration, Utc};
use parking_lot::RwLock;

use crate::{
    create::{CreateJob, CreateStatus},
    error::{GameError, GameResult},
    game::{Game, GameConfig, GameRuntimeSettings, ReplayProgressCallback},
    handle::GameHandle,
    playback::{PlaybackJob, PlaybackStatus, PlaybackTrack, build_track},
    resume::{ResumeJob, ResumeStatus},
    updates::fresh_update_epoch,
};

const FINISHED_JOB_TTL_SECONDS: i64 = 30 * 60;
const MIN_MAX_TURNS: u32 = 1;

#[derive(Clone)]
pub struct GameServiceConfig {
    pub token_signer: TokenSigner,
    pub catalog: Arc<CardCatalog>,
    pub importer: DeckImporter,
    pub engine_driver: Arc<dyn EngineDriver>,
    pub timeline: Arc<dyn GameTimeline>,
    pub game_store: Option<Arc<dyn GameStore>>,
    pub message_store: Option<Arc<dyn MessageStore>>,
    pub default_max_turns: u32,
    pub default_message_timeout: Duration,
    pub default_action_timeout: Duration,
}

#[derive(Clone)]
pub struct CreatedGame {
    pub game: GameHandle,
    pub metadata: GameMetadata,
    pub seat_tokens: Vec<SeatToken>,
    pub seat_handles: Vec<SeatHandleToken>,
    pub spectator_token: SpectatorToken,
    pub admin_token: AdminToken,
}

/// Freshly signed tokens for an existing (live or persisted) game. The web
/// adapter uses these server-side to resolve anonymous/admin browser session
/// viewers and to hand seat tokens to the admin on demand.
#[derive(Clone)]
pub struct GameTokens {
    pub seat_tokens: Vec<SeatToken>,
    pub seat_handles: Vec<SeatHandleToken>,
    pub spectator_token: SpectatorToken,
    pub admin_token: AdminToken,
}

#[derive(Clone)]
pub struct GameService {
    inner: Arc<ServiceInner>,
}

struct ServiceInner {
    config: GameServiceConfig,
    games: RwLock<HashMap<GameId, Arc<Game>>>,
    creates: RwLock<HashMap<GameId, Arc<CreateJob>>>,
    resumes: RwLock<HashMap<GameId, Arc<ResumeJob>>>,
    playbacks: RwLock<HashMap<GameId, Arc<PlaybackJob>>>,
    game_live_hook: RwLock<Option<Arc<dyn Fn(GameId) + Send + Sync>>>,
}

struct RuntimeSettings {
    max_turns: u32,
    message_timeout: Duration,
    action_timeout: Duration,
    table_talk: TableTalkMode,
    tts: NarrationSettings,
    seat_agents: Vec<SeatAgentSettings>,
}

impl RuntimeSettings {
    fn resolve(config: &GameServiceConfig, setup: &GameSetup) -> Self {
        Self {
            max_turns: setup.max_turns.unwrap_or(config.default_max_turns).max(MIN_MAX_TURNS),
            message_timeout: setup.message_timeout.unwrap_or(config.default_message_timeout),
            action_timeout: setup.action_timeout.unwrap_or(config.default_action_timeout),
            table_talk: setup.table_talk.unwrap_or(TableTalkMode::Off),
            tts: setup.tts.clone().unwrap_or_default(),
            seat_agents: setup.seats.iter().map(|seat| seat.agent.clone()).collect(),
        }
    }
}

impl GameService {
    pub fn new(config: GameServiceConfig) -> Self {
        Self {
            inner: Arc::new(ServiceInner {
                config,
                games: RwLock::new(HashMap::new()),
                creates: RwLock::new(HashMap::new()),
                resumes: RwLock::new(HashMap::new()),
                playbacks: RwLock::new(HashMap::new()),
                game_live_hook: RwLock::new(None),
            }),
        }
    }

    pub async fn create_game(&self, setup: GameSetup) -> GameResult<CreatedGame> {
        let game_id = GameId::new();
        self.create_game_inner(game_id, setup, None).await
    }

    /// Start creating a game in the background and return its progress
    /// immediately. Poll with `create_status`; once ready the snapshot carries
    /// the created game metadata and fresh tokens.
    pub async fn start_create_game(&self, setup: GameSetup) -> GameResult<CreateStatus> {
        let game_id = GameId::new();
        let job = Arc::new(CreateJob::new(game_id));
        {
            let mut creates = self.inner.creates.write();
            prune_finished_create_jobs(&mut creates, job_cutoff());
            creates.insert(game_id, job.clone());
        }
        let service = self.clone();
        let job_task = job.clone();
        tokio::spawn(async move {
            match service.create_game_inner(game_id, setup, Some(&job_task)).await {
                Ok(created) => job_task.mark_ready(created),
                Err(error) => job_task.mark_failed(error.to_string()),
            };
        });
        Ok(job.snapshot())
    }

    /// Report creation progress for an in-flight or finished creation job,
    /// falling back to a live game if the job is no longer tracked.
    pub async fn create_status(&self, game_id: GameId) -> GameResult<CreateStatus> {
        if let Some(job) = self.tracked_create_job(game_id) {
            return Ok(job.snapshot());
        }
        let Some(created) = self.live_created_game(game_id).await? else {
            return Err(CoreError::GameNotFound(game_id).into());
        };
        Ok(CreateStatus::ready(game_id, created))
    }

    fn tracked_create_job(&self, game_id: GameId) -> Option<Arc<CreateJob>> {
        let mut creates = self.inner.creates.write();
        prune_finished_create_jobs(&mut creates, job_cutoff());
        creates.get(&game_id).cloned()
    }

    async fn create_game_inner(
        &self,
        game_id: GameId,
        mut setup: GameSetup,
        job: Option<&Arc<CreateJob>>,
    ) -> GameResult<CreatedGame> {
        apply_create_defaults(&mut setup);
        setup.validate()?;
        let progress_job = job.cloned();
        let mut engine_setup = prepare_engine_setup_with_progress(
            self.inner.config.catalog.clone(),
            &self.inner.config.importer,
            &setup,
            move |progress| {
                if let Some(job) = &progress_job {
                    job.apply_setup_progress(progress);
                }
            },
        )
        .await?;
        let runtime = RuntimeSettings::resolve(&self.inner.config, &setup);
        engine_setup.max_turns = runtime.max_turns;
        let priority_prompt_policy = engine_setup.priority_prompt_policy;
        let silent_seats = silent_seat_ids(&setup);
        if let Some(job) = job {
            job.set_starting_engine();
        }

        let metadata = initial_metadata(game_id, &engine_setup, Utc::now());
        let seat_ids = engine_setup.seats.iter().map(|seat| seat.seat);
        let (seat_tokens, seat_handles, spectator_token, admin_token) = self.issue_tokens(game_id, seat_ids)?;
        let stored_setup = resolved_setup(&setup, &engine_setup, &runtime);

        if let Some(store) = &self.inner.config.game_store {
            let record = GameRecord {
                metadata: metadata.clone(),
                setup: stored_setup,
            };
            store.save_game(&record).await.map_err(GameError::Core)?;
        }

        let game = self.new_game(
            game_id,
            metadata.clone(),
            &runtime,
            engine_setup.seed,
            silent_seats,
            priority_prompt_policy,
            None,
        );
        // Greetings are posted before the engine is attached, so they never
        // depend on (or wait for) the pregame mulligan phase, which starts with
        // the first engine decision.
        if setup.seats.iter().any(|seat| seat.greeting.is_some()) {
            let greetings: Vec<String> = setup
                .seats
                .iter()
                .map(|seat| seat.greeting.clone().unwrap_or_default())
                .collect();
            game.seed_greetings(&greetings).await?;
        }
        let session = self.inner.config.engine_driver.spawn(engine_setup)?;
        self.inner.games.write().insert(game_id, game.clone());
        game.attach_engine(session);
        let handle = GameHandle::new(game);
        self.notify_game_live(game_id);

        Ok(CreatedGame {
            game: handle,
            metadata,
            seat_tokens,
            seat_handles,
            spectator_token,
            admin_token,
        })
    }

    fn new_game(
        &self,
        game_id: GameId,
        metadata: GameMetadata,
        runtime: &RuntimeSettings,
        seed: u64,
        silent_seats: BTreeSet<SeatId>,
        priority_prompt_policy: PriorityPromptPolicy,
        replay_progress: Option<ReplayProgressCallback>,
    ) -> Arc<Game> {
        Arc::new(Game::new(GameConfig {
            id: game_id,
            token_signer: self.inner.config.token_signer.clone(),
            timeline: self.inner.config.timeline.clone(),
            game_store: self.inner.config.game_store.clone(),
            message_store: self.inner.config.message_store.clone(),
            metadata,
            seed,
            settings: GameRuntimeSettings {
                table_talk: runtime.table_talk,
                message_timeout: runtime.message_timeout,
                action_timeout: runtime.action_timeout,
                tts: runtime.tts.clone(),
                seat_agents: runtime.seat_agents.clone(),
            },
            silent_seats,
            simulator_revision: SimulatorRevision::CURRENT,
            priority_prompt_policy,
            replay_progress,
        }))
    }

    fn issue_tokens(
        &self,
        game_id: GameId,
        seats: impl IntoIterator<Item = SeatId>,
    ) -> GameResult<(Vec<SeatToken>, Vec<SeatHandleToken>, SpectatorToken, AdminToken)> {
        let seats: Vec<SeatId> = seats.into_iter().collect();
        let mut seat_tokens = Vec::with_capacity(seats.len());
        let mut seat_handles = Vec::with_capacity(seats.len());
        for seat in seats {
            seat_tokens.push(self.inner.config.token_signer.issue_seat(game_id, seat)?);
            seat_handles.push(self.inner.config.token_signer.issue_seat_handle(game_id, seat)?);
        }
        let spectator_token = self.inner.config.token_signer.issue_spectator(game_id)?;
        let admin_token = self.inner.config.token_signer.issue_admin(game_id)?;
        Ok((seat_tokens, seat_handles, spectator_token, admin_token))
    }

    /// Start resuming a persisted running game in the background and return
    /// its current progress. Calling this again (or `resume_status`) polls the
    /// same job; once ready the snapshot carries fresh tokens.
    pub async fn resume_game(&self, game_id: GameId) -> GameResult<ResumeStatus> {
        if let Some(job) = self.tracked_resume_job(game_id) {
            return Ok(job.snapshot());
        }
        if let Some(status) = self.live_resume_status(game_id).await? {
            return Ok(status);
        }

        self.load_resume_record(game_id).await?;
        let job = Arc::new(ResumeJob::new(game_id));
        {
            let mut resumes = self.inner.resumes.write();
            prune_finished_resume_jobs(&mut resumes, job_cutoff());
            if let Some(existing) = resumes.get(&game_id) {
                return Ok(existing.snapshot());
            }
            resumes.insert(game_id, job.clone());
        }
        let service = self.clone();
        let job_task = job.clone();
        tokio::spawn(async move {
            if let Err(error) = service.run_resume_job(game_id, &job_task).await {
                job_task.mark_failed(error.to_string());
            }
        });
        Ok(job.snapshot())
    }

    /// Report resume progress for a live game or an in-flight/finished resume job.
    pub async fn resume_status(&self, game_id: GameId) -> GameResult<ResumeStatus> {
        if let Some(job) = self.tracked_resume_job(game_id) {
            return Ok(job.snapshot());
        }
        self.live_resume_status(game_id)
            .await?
            .ok_or_else(|| CoreError::GameNotFound(game_id).into())
    }

    fn tracked_resume_job(&self, game_id: GameId) -> Option<Arc<ResumeJob>> {
        let mut resumes = self.inner.resumes.write();
        prune_finished_resume_jobs(&mut resumes, job_cutoff());
        resumes.get(&game_id).cloned()
    }

    async fn load_resume_record(&self, game_id: GameId) -> GameResult<GameRecord> {
        let store = self
            .inner
            .config
            .game_store
            .as_ref()
            .ok_or_else(|| CoreError::GameNotResumable(game_id))?;
        let record = store
            .game_record(game_id)
            .await
            .map_err(GameError::Core)?
            .ok_or(CoreError::GameNotFound(game_id))?;
        if record.metadata.is_terminal() && !is_recoverable_legacy_abort(&record.metadata) {
            return Err(CoreError::GameNotResumable(game_id).into());
        }
        Ok(record)
    }

    async fn live_created_game(&self, game_id: GameId) -> GameResult<Option<CreatedGame>> {
        let Some(game) = self.inner.games.read().get(&game_id).cloned() else {
            return Ok(None);
        };
        let metadata = game.metadata();
        let seat_ids = metadata.seats.iter().map(|seat| seat.seat);
        let (seat_tokens, seat_handles, spectator_token, admin_token) = self.issue_tokens(game_id, seat_ids)?;
        Ok(Some(CreatedGame {
            game: GameHandle::new(game),
            metadata,
            seat_tokens,
            seat_handles,
            spectator_token,
            admin_token,
        }))
    }

    async fn live_resume_status(&self, game_id: GameId) -> GameResult<Option<ResumeStatus>> {
        let Some(created) = self.live_created_game(game_id).await? else {
            return Ok(None);
        };
        let total_actions = self.persisted_action_count(game_id).await?;
        Ok(Some(ResumeStatus::ready(game_id, created, total_actions)))
    }

    async fn persisted_action_count(&self, game_id: GameId) -> GameResult<u32> {
        let Some(store) = self.inner.config.game_store.as_ref() else {
            return Ok(0);
        };
        let actions = store.game_actions(game_id).await.map_err(GameError::Core)?;
        Ok(u32::try_from(actions.len()).unwrap_or(u32::MAX))
    }

    async fn run_resume_job(&self, game_id: GameId, job: &Arc<ResumeJob>) -> GameResult<()> {
        let store = self
            .inner
            .config
            .game_store
            .as_ref()
            .ok_or_else(|| CoreError::GameNotResumable(game_id))?;
        let GameRecord { metadata, setup } = self.load_resume_record(game_id).await?;
        setup.validate()?;
        let setup_policy = setup.resolved_priority_prompt_policy();
        job.set_loading_action_log();
        let (metadata, committed) = self.load_or_recover_actions(game_id, store, metadata).await?;
        let total_actions = u32::try_from(committed.len()).unwrap_or(u32::MAX);

        job.set_preparing_setup(total_actions);
        let runtime = RuntimeSettings::resolve(&self.inner.config, &setup);
        let mut engine_setup =
            prepare_engine_setup(self.inner.config.catalog.clone(), &self.inner.config.importer, &setup).await?;
        engine_setup.max_turns = runtime.max_turns;
        let priority_prompt_policy = engine_setup.priority_prompt_policy;
        let silent_seats = silent_seat_ids(&setup);

        job.set_replaying(total_actions);
        let replay = build_replay_actions(&setup, setup_policy, committed);
        let progress_job = job.clone();
        let progress: ReplayProgressCallback = Arc::new(move |replayed, total| {
            progress_job.set_replayed_progress(replayed, total);
        });
        let game = self.new_game(
            game_id,
            metadata,
            &runtime,
            engine_setup.seed,
            silent_seats,
            priority_prompt_policy,
            Some(progress),
        );
        game.start_update_epoch(fresh_update_epoch());
        game.load_messages().await?;
        let session = self.inner.config.engine_driver.spawn_replay(engine_setup.clone(), replay)?;
        game.attach_engine(session);
        game.wait_until_ready().await;
        if let Some(error) = game.take_replay_failure() {
            game.shutdown();
            return Err(GameError::Mtg(error));
        }
        // Only publish the game once replay has settled so resume_status never
        // reports a live game that is still replaying.
        self.inner.games.write().insert(game_id, game.clone());
        let metadata = game.metadata();
        let seat_ids = engine_setup.seats.iter().map(|seat| seat.seat);
        let (seat_tokens, seat_handles, spectator_token, admin_token) = self.issue_tokens(game_id, seat_ids)?;
        let created = CreatedGame {
            game: GameHandle::new(game),
            metadata,
            seat_tokens,
            seat_handles,
            spectator_token,
            admin_token,
        };
        job.mark_ready(created, total_actions);
        self.notify_game_live(game_id);
        Ok(())
    }

    async fn load_or_recover_actions(
        &self,
        game_id: GameId,
        store: &Arc<dyn GameStore>,
        mut metadata: GameMetadata,
    ) -> GameResult<(GameMetadata, Vec<CommittedGameAction>)> {
        let legacy_abort_recovery = is_recoverable_legacy_abort(&metadata);
        let mut committed = store.game_actions(game_id).await.map_err(GameError::Core)?;
        if legacy_abort_recovery {
            let Some(last) = committed.last() else {
                return Err(CoreError::GameNotResumable(game_id).into());
            };
            if last.simulator_revision.is_some() {
                return Err(CoreError::GameNotResumable(game_id).into());
            }
            let rejected_action_id = last.action_id;
            let abort_cutoff = metadata.updated_at;
            committed.pop();
            store
                .remove_game_action(game_id, rejected_action_id)
                .await
                .map_err(GameError::Core)?;
            self.inner
                .config
                .timeline
                .remove_events_after(game_id, abort_cutoff)
                .await
                .map_err(GameError::Core)?;
            metadata.terminal = None;
            metadata.pending_seat = None;
            store.update_game_metadata(&metadata).await.map_err(GameError::Core)?;
        }
        Ok((metadata, committed))
    }

    /// Start (or reuse) a playback-track build for a game. The track is
    /// reconstructed deterministically from the persisted setup and committed
    /// action log, so it works for finished games and for live games with a
    /// store configured. Poll the returned status until `state == Ready`.
    pub async fn start_playback(&self, game_id: GameId) -> GameResult<PlaybackStatus> {
        // Fresh live games keep an incremental public-state track in memory;
        // serve it directly so scrubbing works while the game is still live
        // and grows with new decisions.
        if let Some(game) = self.inner.games.read().get(&game_id).cloned()
            && let Some(track) = game.playback_track()
        {
            return Ok(PlaybackStatus::ready(game_id, Arc::new(track)));
        }
        {
            let mut playbacks = self.inner.playbacks.write();
            prune_finished_playback_jobs(&mut playbacks, job_cutoff());
            if let Some(job) = playbacks.get(&game_id) {
                return Ok(job.snapshot());
            }
        }
        let store = self
            .inner
            .config
            .game_store
            .as_ref()
            .ok_or_else(|| CoreError::GameNotReplayable {
                reason: "game storage is not configured".to_owned(),
            })?;
        let exists = store.game_record(game_id).await.map_err(GameError::Core)?;
        if exists.is_none() {
            return Err(CoreError::GameNotFound(game_id).into());
        }
        let job = Arc::new(PlaybackJob::new(game_id));
        {
            let mut playbacks = self.inner.playbacks.write();
            prune_finished_playback_jobs(&mut playbacks, job_cutoff());
            if let Some(existing) = playbacks.get(&game_id) {
                return Ok(existing.snapshot());
            }
            playbacks.insert(game_id, job.clone());
        }
        let service = self.clone();
        let job_task = job.clone();
        tokio::spawn(async move {
            if let Err(error) = service.run_playback_job(game_id, &job_task).await {
                job_task.mark_failed(error.to_string());
            }
        });
        Ok(job.snapshot())
    }

    /// Read the current playback build status, starting the build on first
    /// request.
    pub async fn playback_status(&self, game_id: GameId) -> GameResult<PlaybackStatus> {
        self.start_playback(game_id).await
    }

    async fn run_playback_job(&self, game_id: GameId, job: &Arc<PlaybackJob>) -> GameResult<()> {
        let store = self
            .inner
            .config
            .game_store
            .as_ref()
            .ok_or_else(|| CoreError::GameNotReplayable {
                reason: "game storage is not configured".to_owned(),
            })?;
        let record = store
            .game_record(game_id)
            .await
            .map_err(GameError::Core)?
            .ok_or(CoreError::GameNotFound(game_id))?;
        let GameRecord { metadata, setup } = record;
        setup.validate()?;
        let setup_policy = setup.resolved_priority_prompt_policy();
        job.set_loading_action_log();
        let actions = store.game_actions(game_id).await.map_err(GameError::Core)?;
        let total_actions = u32::try_from(actions.len()).unwrap_or(u32::MAX);

        job.set_preparing_setup(total_actions);
        let runtime = RuntimeSettings::resolve(&self.inner.config, &setup);
        let mut engine_setup =
            prepare_engine_setup(self.inner.config.catalog.clone(), &self.inner.config.importer, &setup).await?;
        engine_setup.max_turns = runtime.max_turns;

        job.set_replaying(total_actions);
        let replay = build_replay_actions(&setup, setup_policy, actions.clone());
        let mut session = self.inner.config.engine_driver.spawn_replay(engine_setup, replay)?;
        let mut snapshots = Vec::new();
        let mut final_snapshot = None;
        loop {
            let Some(event) = session.next_event().await else {
                session.stop();
                return Err(GameError::Engine("engine session closed before playback completed".to_owned()));
            };
            match event {
                EngineEvent::ReplaySnapshot { index, snapshot } => snapshots.push((index, snapshot)),
                EngineEvent::ReplayProgress { replayed, total } => job.set_replayed_progress(replayed, total),
                EngineEvent::Decision(request) => {
                    final_snapshot = Some(request.snapshot);
                    break;
                }
                EngineEvent::Finished { snapshot, .. } => {
                    final_snapshot = Some(snapshot);
                    break;
                }
                EngineEvent::ReplayFailed { error } => {
                    session.stop();
                    return Err(GameError::Mtg(error));
                }
                EngineEvent::Failed { error } => {
                    session.stop();
                    return Err(GameError::Engine(error));
                }
                EngineEvent::Events { .. } | EngineEvent::TurnCompleted { .. } => {}
            }
        }
        session.stop();
        drop(session);

        let messages = match &self.inner.config.message_store {
            Some(store) => store.messages_for_game(game_id).await.unwrap_or_default(),
            None => Vec::new(),
        };
        let track: Arc<PlaybackTrack> =
            Arc::new(build_track(game_id, &metadata, &actions, snapshots, final_snapshot, messages));
        job.mark_ready(track);
        Ok(())
    }

    pub fn catalog(&self) -> &Arc<CardCatalog> { &self.inner.config.catalog }

    /// Register (or clear) a callback invoked whenever a created or resumed game
    /// becomes live. Used by server composition to start integrated seat agents.
    pub fn set_game_live_hook(&self, hook: Option<Arc<dyn Fn(GameId) + Send + Sync>>) {
        *self.inner.game_live_hook.write() = hook;
    }

    fn notify_game_live(&self, game_id: GameId) {
        let hook = self.inner.game_live_hook.read().clone();
        if let Some(hook) = hook {
            hook(game_id);
        }
    }

    /// Issue fresh tokens scoped to an existing game (live or persisted).
    pub async fn game_tokens(&self, game_id: GameId) -> GameResult<GameTokens> {
        let metadata = self.game_metadata(game_id).await?;
        let seat_ids = metadata.seats.iter().map(|seat| seat.seat);
        let (seat_tokens, seat_handles, spectator_token, admin_token) = self.issue_tokens(game_id, seat_ids)?;
        Ok(GameTokens {
            seat_tokens,
            seat_handles,
            spectator_token,
            admin_token,
        })
    }

    /// Committed action log for a game, oldest first. Empty when no store is
    /// configured (nothing was persisted).
    pub async fn game_actions(&self, game_id: GameId) -> GameResult<Vec<CommittedGameAction>> {
        let Some(store) = &self.inner.config.game_store else {
            return Ok(Vec::new());
        };
        store.game_actions(game_id).await.map_err(GameError::Core)
    }

    /// Persisted creation setup for a game, when available.
    pub async fn game_setup(&self, game_id: GameId) -> GameResult<Option<GameSetup>> {
        let Some(store) = &self.inner.config.game_store else {
            return Ok(None);
        };
        Ok(store
            .game_record(game_id)
            .await
            .map_err(GameError::Core)?
            .map(|record| record.setup))
    }

    pub async fn game_metadata(&self, game_id: GameId) -> GameResult<GameMetadata> {
        if let Some(game) = self.inner.games.read().get(&game_id) {
            return Ok(game.metadata());
        }
        let Some(store) = &self.inner.config.game_store else {
            return Err(CoreError::GameNotFound(game_id).into());
        };
        let record = store.game_record(game_id).await.map_err(GameError::Core)?;
        record
            .map(|record| record.metadata)
            .ok_or_else(|| CoreError::GameNotFound(game_id).into())
    }

    pub async fn games(&self, page: ListGamesRequest) -> GameResult<GameListPage> {
        let page = ListGamesRequest::new(page.offset, page.limit)?;
        let mut by_id: HashMap<GameId, GameMetadata> = HashMap::new();
        if let Some(store) = &self.inner.config.game_store {
            for metadata in all_persisted_games(store.as_ref()).await? {
                by_id.insert(metadata.game_id, metadata);
            }
        }
        for game in self.inner.games.read().values() {
            let metadata = game.metadata();
            by_id.insert(metadata.game_id, metadata);
        }
        let mut summaries: Vec<GameMetadata> = by_id.into_values().collect();
        summaries.sort_by(|left, right| {
            right
                .created_at
                .cmp(&left.created_at)
                .then_with(|| left.game_id.cmp(&right.game_id))
        });
        let total = summaries.len();
        let games = summaries.into_iter().skip(page.offset).take(page.limit).collect();
        let next_offset = next_offset(total, page.offset, page.limit);
        Ok(GameListPage {
            games,
            total,
            next_offset,
        })
    }

    /// Snapshots of creation jobs still in progress, newest first. Finished
    /// jobs stay out; ready games are covered by `games`/the store.
    pub fn creating_games(&self) -> Vec<CreateStatus> {
        let mut creates = self.inner.creates.write();
        prune_finished_create_jobs(&mut creates, job_cutoff());
        let mut statuses: Vec<CreateStatus> = creates.values().filter_map(|job| job.in_progress_snapshot()).collect();
        statuses.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
        statuses
    }

    pub fn game(&self, game_id: GameId) -> GameResult<GameHandle> {
        self.inner
            .games
            .read()
            .get(&game_id)
            .cloned()
            .map(GameHandle::new)
            .ok_or_else(|| GameError::Core(CoreError::GameNotFound(game_id)))
    }

    pub fn verify_token(&self, token: &Token) -> GameResult<TokenClaims> {
        self.inner.config.token_signer.verify(token).map_err(GameError::Core)
    }

    pub fn verify_seat_scope(&self, token: &SeatToken) -> GameResult<SeatScope> {
        self.inner
            .config
            .token_signer
            .verify_seat_scope(token)
            .map_err(GameError::Core)
    }

    pub fn shutdown(&self) {
        let games: Vec<Arc<Game>> = self.inner.games.read().values().cloned().collect();
        for game in games {
            game.shutdown();
        }
    }
}

fn job_cutoff() -> DateTime<Utc> { Utc::now() - Duration::seconds(FINISHED_JOB_TTL_SECONDS) }

fn prune_finished_create_jobs(jobs: &mut HashMap<GameId, Arc<CreateJob>>, cutoff: DateTime<Utc>) {
    jobs.retain(|_, job| !job.is_finished() || job.updated_at() >= cutoff);
}

fn prune_finished_resume_jobs(jobs: &mut HashMap<GameId, Arc<ResumeJob>>, cutoff: DateTime<Utc>) {
    jobs.retain(|_, job| !job.is_finished() || job.updated_at() >= cutoff);
}

fn prune_finished_playback_jobs(jobs: &mut HashMap<GameId, Arc<PlaybackJob>>, cutoff: DateTime<Utc>) {
    jobs.retain(|_, job| !job.is_finished() || job.updated_at() >= cutoff);
}

fn apply_create_defaults(setup: &mut GameSetup) {
    if setup.priority_prompt_policy.is_none() {
        setup.priority_prompt_policy = Some(PriorityPromptPolicy::CURRENT);
    }
    if setup.simulator_revision.is_none() {
        setup.simulator_revision = Some(SimulatorRevision::CURRENT);
    }
}

fn initial_metadata(game_id: GameId, engine_setup: &EngineSetup, now: DateTime<Utc>) -> GameMetadata {
    let seats = engine_setup
        .seats
        .iter()
        .map(|prepared| SeatMetadata {
            seat: prepared.seat,
            player_name: prepared.player_name.clone(),
            deck_name: prepared.deck.name.clone(),
            commanders: prepared.deck.commander_names().map(str::to_owned).collect(),
        })
        .collect();
    GameMetadata {
        game_id,
        terminal: None,
        round: 0,
        turn: 0,
        phase: String::new(),
        step: None,
        active_seat: None,
        priority_seat: None,
        pending_seat: None,
        seats,
        created_at: now,
        updated_at: now,
    }
}

fn build_replay_actions(
    setup: &GameSetup,
    setup_policy: PriorityPromptPolicy,
    committed: Vec<CommittedGameAction>,
) -> Vec<ReplayAction> {
    committed
        .into_iter()
        .enumerate()
        .map(|(index, action)| {
            let (legacy_revision, legacy_policy) = setup.resolve_legacy_action(index, action.committed_at);
            let simulator_revision = action.simulator_revision.unwrap_or(legacy_revision);
            let priority_prompt_policy = match action.priority_prompt_policy {
                Some(policy) => policy,
                None if action.simulator_revision.is_some() => setup_policy,
                None => legacy_policy,
            };
            ReplayAction {
                seat: action.seat,
                payload: action.payload,
                simulator_revision,
                priority_prompt_policy,
            }
        })
        .collect()
}

fn is_recoverable_legacy_abort(metadata: &agent_knights_core::GameMetadata) -> bool {
    match metadata.terminal.as_ref() {
        Some(GameTerminal::Aborted { error }) => error.starts_with("engine error: Response error:"),
        Some(GameTerminal::Finished { .. }) | None => false,
    }
}

fn silent_seat_ids(setup: &GameSetup) -> BTreeSet<SeatId> {
    setup
        .seats
        .iter()
        .enumerate()
        .filter(|(_, seat)| seat.silent)
        .map(|(index, _)| SeatId::from_index(index))
        .collect()
}

fn resolved_setup(setup: &GameSetup, engine_setup: &EngineSetup, runtime: &RuntimeSettings) -> GameSetup {
    let seats = engine_setup
        .seats
        .iter()
        .enumerate()
        .map(|(index, engine_seat)| {
            let requested = setup.seats.get(index);
            SeatSetup {
                deck: engine_seat.deck.to_decklist(),
                deck_name: Some(engine_seat.deck.name.clone()),
                player_name: Some(engine_seat.player_name.clone()),
                greeting: requested.and_then(|seat| seat.greeting.clone()),
                silent: requested.is_some_and(|seat| seat.silent),
                deck_source: engine_seat.deck.source.clone(),
                agent: requested.map(|seat| seat.agent.clone()).unwrap_or_default(),
            }
        })
        .collect();
    GameSetup {
        seats,
        base_seed: Some(engine_setup.seed),
        max_turns: Some(engine_setup.max_turns),
        message_timeout: Some(runtime.message_timeout),
        action_timeout: Some(runtime.action_timeout),
        table_talk: Some(runtime.table_talk),
        tts: Some(runtime.tts.clone()),
        priority_prompt_policy: Some(engine_setup.priority_prompt_policy),
        simulator_revision: Some(setup.resolved_simulator_revision()),
        simulator_revision_segments: setup.simulator_revision_segments.clone(),
        lazy_priority_seats: setup.lazy_priority_seats.clone(),
    }
}

async fn all_persisted_games(store: &dyn GameStore) -> GameResult<Vec<GameMetadata>> {
    let mut all = Vec::new();
    let mut offset = 0usize;
    loop {
        let page = store
            .games_page(ListGamesRequest::new(offset, MAX_PAGE_LIMIT).map_err(GameError::Core)?)
            .await
            .map_err(GameError::Core)?;
        let count = page.games.len();
        all.extend(page.games);
        match page.next_offset {
            Some(next) if count > 0 => offset = next,
            _ => break,
        }
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finished_jobs_are_evicted_past_the_cutoff_but_active_jobs_stay() {
        let now = Utc::now();
        let finished_create_id = GameId::new();
        let finished_create = Arc::new(CreateJob::new(finished_create_id));
        assert!(finished_create.mark_failed("boom".to_owned()));
        let active_create_id = GameId::new();
        let active_create = Arc::new(CreateJob::new(active_create_id));
        let finished_resume_id = GameId::new();
        let finished_resume = Arc::new(ResumeJob::new(finished_resume_id));
        assert!(finished_resume.mark_failed("boom".to_owned()));

        let mut creates = HashMap::from([
            (finished_create_id, finished_create.clone()),
            (active_create_id, active_create.clone()),
        ]);
        let mut resumes = HashMap::from([(finished_resume_id, finished_resume.clone())]);

        prune_finished_create_jobs(&mut creates, now + Duration::seconds(1));
        prune_finished_resume_jobs(&mut resumes, now + Duration::seconds(1));
        assert!(!creates.contains_key(&finished_create_id));
        assert!(creates.contains_key(&active_create_id), "in-progress jobs are kept");
        assert!(resumes.is_empty());

        let mut creates = HashMap::from([(finished_create_id, finished_create)]);
        let mut resumes = HashMap::from([(finished_resume_id, finished_resume)]);
        prune_finished_create_jobs(&mut creates, now - Duration::seconds(1));
        prune_finished_resume_jobs(&mut resumes, now - Duration::seconds(1));
        assert!(
            creates.contains_key(&finished_create_id),
            "recent finished jobs are kept until TTL"
        );
        assert!(resumes.contains_key(&finished_resume_id));
    }
}
