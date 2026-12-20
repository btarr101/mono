use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

use agent_knights_core::{
    AdminToken, CommittedGameAction, CoreError, GameActionId, GameId, GameListPage, GameMetadata, GameRecord, GameSetup,
    GameStatus, GameStore, GameTimeline, ListGamesRequest, MessageStore, PriorityPromptPolicy, SeatHandleToken, SeatId,
    SeatMetadata, SeatScope, SeatToken, SimulatorRevision, SpectatorToken, TableTalkMode, Token, TokenClaims, TokenSigner,
    pagination::{MAX_PAGE_LIMIT, next_offset},
};
use agent_knights_mtg::{
    CardCatalog, DeckImporter, EngineDriver, EngineSetup, ReplayAction, prepare_engine_setup, prepare_engine_setup_with_progress,
};
use chrono::{Duration, Utc};
use parking_lot::RwLock;

use crate::{
    create::{CreateJob, CreatePhase, CreateState, CreateStatus},
    error::{GameError, GameResult},
    game::{Game, ReplayProgressCallback},
    handle::GameHandle,
    resume::{ResumeJob, ResumePhase, ResumeState, ResumeStatus},
};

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
}

impl GameService {
    pub fn new(config: GameServiceConfig) -> Self {
        Self {
            inner: Arc::new(ServiceInner {
                config,
                games: RwLock::new(HashMap::new()),
                creates: RwLock::new(HashMap::new()),
                resumes: RwLock::new(HashMap::new()),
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
        self.inner.creates.write().insert(game_id, job.clone());
        let service = self.clone();
        let job_task = job.clone();
        tokio::spawn(async move {
            match service.create_game_inner(game_id, setup, Some(&job_task)).await {
                Ok(created) => job_task.mark_ready(created),
                Err(error) => job_task.mark_failed(error.to_string()),
            }
        });
        Ok(job.snapshot())
    }

    /// Report creation progress for an in-flight or finished creation job,
    /// falling back to a live game if the job is no longer tracked.
    pub async fn create_status(&self, game_id: GameId) -> GameResult<CreateStatus> {
        if let Some(job) = self.inner.creates.read().get(&game_id).cloned() {
            return Ok(job.snapshot());
        }
        let Some(created) = self.live_created_game(game_id).await? else {
            return Err(CoreError::GameNotFound(game_id).into());
        };
        Ok(CreateStatus {
            game_id,
            state: CreateState::Ready,
            phase: CreatePhase::Ready,
            progress_percent: 100,
            message: None,
            updated_at: Utc::now(),
            created: Some(created),
        })
    }

    async fn create_game_inner(
        &self,
        game_id: GameId,
        setup: GameSetup,
        job: Option<&Arc<CreateJob>>,
    ) -> GameResult<CreatedGame> {
        let mut setup = setup;
        if setup.priority_prompt_policy.is_none() {
            setup.priority_prompt_policy = Some(PriorityPromptPolicy::CURRENT);
        }
        if setup.simulator_revision.is_none() {
            setup.simulator_revision = Some(SimulatorRevision::CURRENT);
        }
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
        engine_setup.max_turns = setup.max_turns.unwrap_or(self.inner.config.default_max_turns).max(1);
        let priority_prompt_policy = engine_setup.priority_prompt_policy;
        let seat_count = engine_setup.seats.len();
        let silent_seats = validate_silent_seats(&setup, seat_count)?;
        validate_greetings(&setup, seat_count)?;
        if let Some(job) = job {
            job.set_starting_engine();
        }

        let now = Utc::now();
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
        let metadata = GameMetadata {
            game_id,
            status: agent_knights_core::GameStatus::Running,
            round: 0,
            turn: 0,
            phase: String::new(),
            step: None,
            active_seat: None,
            priority_seat: None,
            pending_seat: None,
            seats,
            outcome: None,
            error: None,
            created_at: now,
            updated_at: now,
        };

        let (seat_tokens, seat_handles, spectator_token, admin_token) = self.issue_tokens(game_id, &engine_setup.seats)?;
        let message_timeout = setup.message_timeout.unwrap_or(self.inner.config.default_message_timeout);
        let action_timeout = setup.action_timeout.unwrap_or(self.inner.config.default_action_timeout);
        let table_talk = setup.table_talk.unwrap_or(TableTalkMode::Off);
        let stored_setup = resolved_setup(&setup, &engine_setup, message_timeout, action_timeout, table_talk);

        if let Some(store) = &self.inner.config.game_store {
            let record = GameRecord {
                metadata: metadata.clone(),
                setup: stored_setup,
            };
            store.save_game(&record).await.map_err(GameError::Core)?;
        }

        let seed = engine_setup.seed;
        let game = Arc::new(Game::new(
            game_id,
            self.inner.config.token_signer.clone(),
            self.inner.config.timeline.clone(),
            self.inner.config.game_store.clone(),
            self.inner.config.message_store.clone(),
            metadata.clone(),
            seed,
            message_timeout,
            action_timeout,
            silent_seats,
            table_talk,
            SimulatorRevision::CURRENT,
            priority_prompt_policy,
            None,
        ));
        if let Some(greetings) = &setup.greetings {
            game.seed_greetings(greetings).await?;
        }
        let session = self.inner.config.engine_driver.spawn(engine_setup)?;
        self.inner.games.write().insert(game_id, game.clone());
        game.attach_engine(session);
        let handle = GameHandle::new(game);

        Ok(CreatedGame {
            game: handle,
            metadata,
            seat_tokens,
            seat_handles,
            spectator_token,
            admin_token,
        })
    }

    fn issue_tokens(
        &self,
        game_id: GameId,
        seats: &[agent_knights_mtg::PreparedSeat],
    ) -> GameResult<(Vec<SeatToken>, Vec<SeatHandleToken>, SpectatorToken, AdminToken)> {
        let mut seat_tokens = Vec::with_capacity(seats.len());
        let mut seat_handles = Vec::with_capacity(seats.len());
        for prepared in seats {
            seat_tokens.push(self.inner.config.token_signer.issue_seat(game_id, prepared.seat)?);
            seat_handles.push(self.inner.config.token_signer.issue_seat_handle(game_id, prepared.seat)?);
        }
        let spectator_token = self.inner.config.token_signer.issue_spectator(game_id)?;
        let admin_token = self.inner.config.token_signer.issue_admin(game_id)?;
        Ok((seat_tokens, seat_handles, spectator_token, admin_token))
    }

    /// Start resuming a persisted running game in the background and return
    /// its current progress. Calling this again (or `resume_status`) polls the
    /// same job; once ready the snapshot carries fresh tokens.
    pub async fn resume_game(&self, game_id: GameId) -> GameResult<ResumeStatus> {
        if let Some(status) = self.live_resume_status(game_id).await? {
            return Ok(status);
        }
        if let Some(job) = self.inner.resumes.read().get(&game_id).cloned() {
            return Ok(job.snapshot());
        }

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
        if record.metadata.status != GameStatus::Running && !is_recoverable_legacy_abort(&record.metadata) {
            return Err(CoreError::GameNotResumable(game_id).into());
        }

        let job = Arc::new(ResumeJob::new(game_id));
        {
            let mut resumes = self.inner.resumes.write();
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
        if let Some(job) = self.inner.resumes.read().get(&game_id).cloned() {
            return Ok(job.snapshot());
        }
        self.live_resume_status(game_id)
            .await?
            .ok_or_else(|| CoreError::GameNotFound(game_id).into())
    }

    async fn live_created_game(&self, game_id: GameId) -> GameResult<Option<CreatedGame>> {
        let Some(game) = self.inner.games.read().get(&game_id).cloned() else {
            return Ok(None);
        };
        let metadata = game.metadata();
        let seats = metadata
            .seats
            .iter()
            .map(|seat| agent_knights_mtg::PreparedSeat {
                seat: seat.seat,
                player_name: seat.player_name.clone(),
                deck: agent_knights_mtg::ResolvedDeck {
                    name: seat.deck_name.clone(),
                    source: None,
                    commander: Vec::new(),
                    mainboard: Vec::new(),
                },
            })
            .collect::<Vec<_>>();
        let (seat_tokens, seat_handles, spectator_token, admin_token) = self.issue_tokens(game_id, &seats)?;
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
        let total_actions = self.persisted_action_count(game_id).await;
        Ok(Some(ResumeStatus {
            game_id,
            state: ResumeState::Ready,
            phase: ResumePhase::Ready,
            replayed_actions: total_actions,
            total_actions,
            progress_percent: 100,
            message: None,
            updated_at: Utc::now(),
            created: Some(created),
        }))
    }

    async fn persisted_action_count(&self, game_id: GameId) -> u32 {
        let Some(store) = self.inner.config.game_store.as_ref() else {
            return 0;
        };
        store
            .game_actions(game_id)
            .await
            .ok()
            .and_then(|actions| u32::try_from(actions.len()).ok())
            .unwrap_or(0)
    }

    async fn run_resume_job(&self, game_id: GameId, job: &Arc<ResumeJob>) -> GameResult<()> {
        let store = self
            .inner
            .config
            .game_store
            .as_ref()
            .ok_or_else(|| CoreError::GameNotResumable(game_id))?;
        let mut record = store
            .game_record(game_id)
            .await
            .map_err(GameError::Core)?
            .ok_or(CoreError::GameNotFound(game_id))?;
        let legacy_abort_recovery = is_recoverable_legacy_abort(&record.metadata);
        if record.metadata.status != GameStatus::Running && !legacy_abort_recovery {
            return Err(CoreError::GameNotResumable(game_id).into());
        }
        let setup = record.setup;
        let setup_policy = setup.resolved_priority_prompt_policy();
        job.set_phase(ResumePhase::LoadingActionLog, None);
        let mut committed = store.game_actions(game_id).await.map_err(GameError::Core)?;
        if legacy_abort_recovery {
            let Some(last) = committed.last() else {
                return Err(CoreError::GameNotResumable(game_id).into());
            };
            if last.simulator_revision.is_some() {
                return Err(CoreError::GameNotResumable(game_id).into());
            }
            let rejected_action_id = last.action_id;
            let abort_cutoff = record.metadata.updated_at;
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
            record.metadata.status = GameStatus::Running;
            record.metadata.error = None;
            record.metadata.pending_seat = None;
            store.update_game_metadata(&record.metadata).await.map_err(GameError::Core)?;
        }
        let total_actions = u32::try_from(committed.len()).unwrap_or(u32::MAX);

        job.set_phase(ResumePhase::PreparingSetup, Some(total_actions));
        let mut engine_setup =
            prepare_engine_setup(self.inner.config.catalog.clone(), &self.inner.config.importer, &setup).await?;
        engine_setup.max_turns = setup.max_turns.unwrap_or(self.inner.config.default_max_turns).max(1);
        let priority_prompt_policy = engine_setup.priority_prompt_policy;
        let silent_seats = validate_silent_seats(&setup, engine_setup.seats.len())?;
        let seed = engine_setup.seed;
        let message_timeout = setup.message_timeout.unwrap_or(self.inner.config.default_message_timeout);
        let action_timeout = setup.action_timeout.unwrap_or(self.inner.config.default_action_timeout);
        let table_talk = setup.table_talk.unwrap_or(TableTalkMode::Off);

        job.set_phase(ResumePhase::Replaying, Some(total_actions));
        let replay = committed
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
            .collect::<Vec<_>>();

        let progress_job = job.clone();
        let progress: ReplayProgressCallback = Arc::new(move |replayed, total| {
            progress_job.set_progress(replayed, total);
        });
        let game = Arc::new(Game::new(
            game_id,
            self.inner.config.token_signer.clone(),
            self.inner.config.timeline.clone(),
            self.inner.config.game_store.clone(),
            self.inner.config.message_store.clone(),
            record.metadata,
            seed,
            message_timeout,
            action_timeout,
            silent_seats,
            table_talk,
            SimulatorRevision::CURRENT,
            priority_prompt_policy,
            Some(progress),
        ));
        let epoch = (GameActionId::new().as_uuid().as_u128() as u32).max(1);
        game.start_update_epoch(epoch);
        game.load_messages().await?;
        let session = self.inner.config.engine_driver.spawn_replay(engine_setup.clone(), replay)?;
        self.inner.games.write().insert(game_id, game.clone());
        game.attach_engine(session);
        game.wait_until_ready().await;
        if let Some(error) = game.take_replay_failure() {
            game.shutdown();
            self.inner.games.write().remove(&game_id);
            return Err(GameError::Mtg(error));
        }
        let metadata = game.metadata();
        let (seat_tokens, seat_handles, spectator_token, admin_token) = self.issue_tokens(game_id, &engine_setup.seats)?;
        let created = CreatedGame {
            game: GameHandle::new(game),
            metadata,
            seat_tokens,
            seat_handles,
            spectator_token,
            admin_token,
        };
        job.mark_ready(created, total_actions);
        Ok(())
    }

    pub fn catalog(&self) -> &Arc<CardCatalog> { &self.inner.config.catalog }

    /// Issue fresh tokens scoped to an existing game (live or persisted).
    pub async fn game_tokens(&self, game_id: GameId) -> GameResult<GameTokens> {
        let metadata = self.game_metadata(game_id).await?;
        let seats = metadata
            .seats
            .iter()
            .map(|seat| agent_knights_mtg::PreparedSeat {
                seat: seat.seat,
                player_name: seat.player_name.clone(),
                deck: agent_knights_mtg::ResolvedDeck {
                    name: seat.deck_name.clone(),
                    source: None,
                    commander: Vec::new(),
                    mainboard: Vec::new(),
                },
            })
            .collect::<Vec<_>>();
        let (seat_tokens, seat_handles, spectator_token, admin_token) = self.issue_tokens(game_id, &seats)?;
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

fn is_recoverable_legacy_abort(metadata: &agent_knights_core::GameMetadata) -> bool {
    metadata.status == GameStatus::Aborted
        && metadata
            .error
            .as_deref()
            .is_some_and(|error| error.starts_with("engine error: Response error:"))
}

fn validate_greetings(setup: &GameSetup, seat_count: usize) -> GameResult<()> {
    if let Some(greetings) = &setup.greetings {
        if greetings.len() != seat_count {
            return Err(CoreError::InvalidGameSetup {
                reason: format!(
                    "greetings must have one entry per seat ({seat_count}), got {}",
                    greetings.len()
                ),
            }
            .into());
        }
    }
    Ok(())
}

fn validate_silent_seats(setup: &GameSetup, seat_count: usize) -> GameResult<BTreeSet<SeatId>> {
    match &setup.silent_seats {
        Some(indices) => {
            let mut seats = BTreeSet::new();
            for index in indices {
                if *index >= seat_count {
                    return Err(CoreError::InvalidGameSetup {
                        reason: format!("silent seat {index} is out of range for {seat_count} seats"),
                    }
                    .into());
                }
                seats.insert(SeatId::from_index(*index));
            }
            Ok(seats)
        }
        None => Ok(BTreeSet::new()),
    }
}

fn resolved_setup(
    setup: &GameSetup,
    engine_setup: &EngineSetup,
    message_timeout: Duration,
    action_timeout: Duration,
    table_talk: TableTalkMode,
) -> GameSetup {
    GameSetup {
        decks: engine_setup.seats.iter().map(|seat| seat.deck.to_decklist()).collect(),
        deck_names: Some(engine_setup.seats.iter().map(|seat| seat.deck.name.clone()).collect()),
        player_names: Some(engine_setup.seats.iter().map(|seat| seat.player_name.clone()).collect()),
        base_seed: Some(engine_setup.seed),
        max_turns: Some(engine_setup.max_turns),
        message_timeout: Some(message_timeout),
        action_timeout: Some(action_timeout),
        greetings: setup.greetings.clone(),
        silent_seats: setup.silent_seats.clone(),
        table_talk: Some(table_talk),
        priority_prompt_policy: Some(engine_setup.priority_prompt_policy),
        simulator_revision: Some(setup.resolved_simulator_revision()),
        deck_sources: Some(engine_setup.seats.iter().map(|seat| seat.deck.source.clone()).collect()),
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
