use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

use agent_knights_core::{
    AdminToken, CoreError, GameActionId, GameId, GameListPage, GameMetadata, GameRecord, GameSetup, GameStatus, GameStore,
    GameTimeline, ListGamesRequest, MessageStore, SeatId, SeatMetadata, SeatScope, SeatToken, SpectatorToken, TableTalkMode,
    Token, TokenClaims, TokenSigner,
    pagination::{MAX_PAGE_LIMIT, next_offset},
};
use agent_knights_mtg::{CardCatalog, DeckImporter, EngineDriver, EngineSetup, ReplayAction, prepare_engine_setup};
use chrono::{Duration, Utc};
use parking_lot::RwLock;

use crate::{
    error::{GameError, GameResult},
    game::Game,
    handle::GameHandle,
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
}

#[derive(Clone)]
pub struct CreatedGame {
    pub game: GameHandle,
    pub metadata: GameMetadata,
    pub seat_tokens: Vec<SeatToken>,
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
}

impl GameService {
    pub fn new(config: GameServiceConfig) -> Self {
        Self {
            inner: Arc::new(ServiceInner {
                config,
                games: RwLock::new(HashMap::new()),
            }),
        }
    }

    pub async fn create_game(&self, setup: GameSetup) -> GameResult<CreatedGame> {
        let mut engine_setup = prepare_engine_setup(&self.inner.config.catalog, &self.inner.config.importer, &setup).await?;
        engine_setup.max_turns = setup.max_turns.unwrap_or(self.inner.config.default_max_turns).max(1);
        let seat_count = engine_setup.seats.len();
        let silent_seats = validate_silent_seats(&setup, seat_count)?;
        validate_greetings(&setup, seat_count)?;

        let game_id = GameId::new();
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

        let (seat_tokens, spectator_token, admin_token) = self.issue_tokens(game_id, &engine_setup.seats)?;
        let message_timeout = setup.message_timeout.unwrap_or(self.inner.config.default_message_timeout);
        let table_talk = setup.table_talk.unwrap_or(TableTalkMode::Off);
        let stored_setup = resolved_setup(&setup, &engine_setup, message_timeout, table_talk);

        if let Some(store) = &self.inner.config.game_store {
            let record = GameRecord {
                metadata: metadata.clone(),
                setup: stored_setup,
            };
            store.save_game(&record).map_err(GameError::Core)?;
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
            silent_seats,
            table_talk,
        ));
        if let Some(greetings) = &setup.greetings {
            game.seed_greetings(greetings)?;
        }
        let session = self.inner.config.engine_driver.spawn(engine_setup)?;
        self.inner.games.write().insert(game_id, game.clone());
        game.attach_engine(session);
        let handle = GameHandle::new(game);

        Ok(CreatedGame {
            game: handle,
            metadata,
            seat_tokens,
            spectator_token,
            admin_token,
        })
    }

    fn issue_tokens(
        &self,
        game_id: GameId,
        seats: &[agent_knights_mtg::PreparedSeat],
    ) -> GameResult<(Vec<SeatToken>, SpectatorToken, AdminToken)> {
        let mut seat_tokens = Vec::with_capacity(seats.len());
        for prepared in seats {
            seat_tokens.push(self.inner.config.token_signer.issue_seat(game_id, prepared.seat)?);
        }
        let spectator_token = self.inner.config.token_signer.issue_spectator(game_id)?;
        let admin_token = self.inner.config.token_signer.issue_admin(game_id)?;
        Ok((seat_tokens, spectator_token, admin_token))
    }

    pub async fn resume_game(&self, game_id: GameId) -> GameResult<CreatedGame> {
        if let Some(game) = self.inner.games.read().get(&game_id).cloned() {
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
            let (seat_tokens, spectator_token, admin_token) = self.issue_tokens(game_id, &seats)?;
            return Ok(CreatedGame {
                game: GameHandle::new(game),
                metadata,
                seat_tokens,
                spectator_token,
                admin_token,
            });
        }

        let store = self
            .inner
            .config
            .game_store
            .as_ref()
            .ok_or_else(|| CoreError::GameNotResumable(game_id))?;
        let record = store
            .game_record(game_id)
            .map_err(GameError::Core)?
            .ok_or(CoreError::GameNotFound(game_id))?;
        if record.metadata.status != GameStatus::Running {
            return Err(CoreError::GameNotResumable(game_id).into());
        }
        let setup = record.setup;
        let mut engine_setup = prepare_engine_setup(&self.inner.config.catalog, &self.inner.config.importer, &setup).await?;
        engine_setup.max_turns = setup.max_turns.unwrap_or(self.inner.config.default_max_turns).max(1);
        let silent_seats = validate_silent_seats(&setup, engine_setup.seats.len())?;
        let seed = engine_setup.seed;
        let message_timeout = setup.message_timeout.unwrap_or(self.inner.config.default_message_timeout);
        let table_talk = setup.table_talk.unwrap_or(TableTalkMode::Off);
        let committed = store.game_actions(game_id).map_err(GameError::Core)?;
        let replay = committed
            .into_iter()
            .map(|action| ReplayAction {
                seat: action.seat,
                payload: action.payload,
            })
            .collect::<Vec<_>>();

        let game = Arc::new(Game::new(
            game_id,
            self.inner.config.token_signer.clone(),
            self.inner.config.timeline.clone(),
            self.inner.config.game_store.clone(),
            self.inner.config.message_store.clone(),
            record.metadata,
            seed,
            message_timeout,
            silent_seats,
            table_talk,
        ));
        let epoch = (GameActionId::new().as_uuid().as_u128() as u32).max(1);
        game.start_update_epoch(epoch);
        game.load_messages()?;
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
        let (seat_tokens, spectator_token, admin_token) = self.issue_tokens(game_id, &engine_setup.seats)?;
        Ok(CreatedGame {
            game: GameHandle::new(game),
            metadata,
            seat_tokens,
            spectator_token,
            admin_token,
        })
    }

    pub fn game_metadata(&self, game_id: GameId) -> GameResult<GameMetadata> {
        if let Some(game) = self.inner.games.read().get(&game_id) {
            return Ok(game.metadata());
        }
        let Some(store) = &self.inner.config.game_store else {
            return Err(CoreError::GameNotFound(game_id).into());
        };
        let record = store.game_record(game_id).map_err(GameError::Core)?;
        record
            .map(|record| record.metadata)
            .ok_or_else(|| CoreError::GameNotFound(game_id).into())
    }

    pub fn games(&self, page: ListGamesRequest) -> GameResult<GameListPage> {
        let page = ListGamesRequest::new(page.offset, page.limit)?;
        let mut by_id: HashMap<GameId, GameMetadata> = HashMap::new();
        if let Some(store) = &self.inner.config.game_store {
            for metadata in all_persisted_games(store.as_ref())? {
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
    table_talk: TableTalkMode,
) -> GameSetup {
    GameSetup {
        decks: engine_setup.seats.iter().map(|seat| seat.deck.to_decklist()).collect(),
        deck_names: Some(engine_setup.seats.iter().map(|seat| seat.deck.name.clone()).collect()),
        player_names: Some(engine_setup.seats.iter().map(|seat| seat.player_name.clone()).collect()),
        base_seed: Some(engine_setup.seed),
        max_turns: Some(engine_setup.max_turns),
        message_timeout: Some(message_timeout),
        greetings: setup.greetings.clone(),
        silent_seats: setup.silent_seats.clone(),
        table_talk: Some(table_talk),
    }
}

fn all_persisted_games(store: &dyn GameStore) -> GameResult<Vec<GameMetadata>> {
    let mut all = Vec::new();
    let mut offset = 0usize;
    loop {
        let page = store
            .games_page(ListGamesRequest::new(offset, MAX_PAGE_LIMIT).map_err(GameError::Core)?)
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
