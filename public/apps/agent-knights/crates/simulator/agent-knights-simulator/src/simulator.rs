use std::{path::PathBuf, sync::Arc};

use agent_knights_core::{GameStore, GameTimeline, MessageAudioStore, MessageStore, ThoughtStore, TokenConfig, TokenSigner};
use agent_knights_game::{GameService, GameServiceConfig};
use agent_knights_mtg::{CardCatalog, DeckImporter, EngineDriver, IronsmithEngine};
use agent_knights_store::{MemoryStore, PostgresStore, SqliteStore};
use agent_knights_thoughts::{ThoughtService, ThoughtServiceConfig};
use chrono::Duration;

use crate::error::SimulatorResult;

pub const DEFAULT_MAX_TURNS: u32 = 200;
pub const DEFAULT_MESSAGE_TIMEOUT_SECONDS: i64 = 60;
pub const DEFAULT_ACTION_TIMEOUT_SECONDS: i64 = 120;
pub const DEFAULT_DECK_IMPORTER_USER_AGENT: &str = "agent-knights/0.1 (Commander playtesting)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreConfig {
    Memory,
    Sqlite(PathBuf),
    Postgres(String),
}

#[derive(Clone)]
pub struct SimulatorConfig {
    pub token_config: TokenConfig,
    pub store: StoreConfig,
    pub cards_path: PathBuf,
    pub default_max_turns: u32,
    pub default_message_timeout: Duration,
    pub default_action_timeout: Duration,
    pub deck_importer_user_agent: String,
}

impl SimulatorConfig {
    pub fn new(cards_path: impl Into<PathBuf>) -> Self {
        Self {
            token_config: TokenConfig::ephemeral(),
            store: StoreConfig::Memory,
            cards_path: cards_path.into(),
            default_max_turns: DEFAULT_MAX_TURNS,
            default_message_timeout: Duration::seconds(DEFAULT_MESSAGE_TIMEOUT_SECONDS),
            default_action_timeout: Duration::seconds(DEFAULT_ACTION_TIMEOUT_SECONDS),
            deck_importer_user_agent: DEFAULT_DECK_IMPORTER_USER_AGENT.to_owned(),
        }
    }

    pub fn with_token_config(mut self, token_config: TokenConfig) -> Self {
        self.token_config = token_config;
        self
    }

    pub fn with_store(mut self, store: StoreConfig) -> Self {
        self.store = store;
        self
    }

    pub fn with_default_max_turns(mut self, default_max_turns: u32) -> Self {
        self.default_max_turns = default_max_turns;
        self
    }

    pub fn with_default_message_timeout(mut self, default_message_timeout: Duration) -> Self {
        self.default_message_timeout = default_message_timeout;
        self
    }

    pub fn with_default_action_timeout(mut self, default_action_timeout: Duration) -> Self {
        self.default_action_timeout = default_action_timeout;
        self
    }

    pub fn with_deck_importer_user_agent(mut self, deck_importer_user_agent: impl Into<String>) -> Self {
        self.deck_importer_user_agent = deck_importer_user_agent.into();
        self
    }
}

#[derive(Clone)]
pub struct Simulator {
    games: GameService,
    thoughts: ThoughtService,
    message_audio_store: Arc<dyn MessageAudioStore>,
}

impl Simulator {
    pub async fn from_config(config: SimulatorConfig) -> SimulatorResult<Self> {
        let catalog = Arc::new(CardCatalog::new(&config.cards_path));
        let engine_driver: Arc<dyn EngineDriver> = Arc::new(IronsmithEngine::new(catalog.clone()));
        Self::from_config_and_driver(config, catalog, engine_driver).await
    }

    pub async fn with_engine_driver(config: SimulatorConfig, engine_driver: Arc<dyn EngineDriver>) -> SimulatorResult<Self> {
        let catalog = Arc::new(CardCatalog::new(&config.cards_path));
        Self::from_config_and_driver(config, catalog, engine_driver).await
    }

    async fn from_config_and_driver(
        config: SimulatorConfig,
        catalog: Arc<CardCatalog>,
        engine_driver: Arc<dyn EngineDriver>,
    ) -> SimulatorResult<Self> {
        match config.store.clone() {
            StoreConfig::Memory => Self::build_with_store(config, catalog, engine_driver, Arc::new(MemoryStore::new())),
            StoreConfig::Sqlite(path) => {
                let store = Arc::new(SqliteStore::open(path)?);
                Self::build_with_store(config, catalog, engine_driver, store)
            }
            StoreConfig::Postgres(database_url) => {
                let store = Arc::new(PostgresStore::connect(&database_url).await?);
                Self::build_with_store(config, catalog, engine_driver, store)
            }
        }
    }

    fn build_with_store<S>(
        config: SimulatorConfig,
        catalog: Arc<CardCatalog>,
        engine_driver: Arc<dyn EngineDriver>,
        store: Arc<S>,
    ) -> SimulatorResult<Self>
    where
        S: GameStore + GameTimeline + MessageAudioStore + MessageStore + ThoughtStore + 'static,
    {
        let importer = DeckImporter::new(&config.deck_importer_user_agent)?;
        let token_signer = TokenSigner::new(config.token_config);
        let timeline: Arc<dyn GameTimeline> = store.clone();
        let game_store: Arc<dyn GameStore> = store.clone();
        let message_store: Arc<dyn MessageStore> = store.clone();
        let thought_store: Arc<dyn ThoughtStore> = store.clone();
        let message_audio_store: Arc<dyn MessageAudioStore> = store;

        let games = GameService::new(GameServiceConfig {
            token_signer: token_signer.clone(),
            catalog,
            importer,
            engine_driver,
            timeline: timeline.clone(),
            game_store: Some(game_store),
            message_store: Some(message_store),
            default_max_turns: config.default_max_turns,
            default_message_timeout: config.default_message_timeout,
            default_action_timeout: config.default_action_timeout,
        });
        let thoughts = ThoughtService::new(ThoughtServiceConfig {
            token_signer,
            timeline,
            thought_store: Some(thought_store),
        });
        Ok(Self {
            games,
            thoughts,
            message_audio_store,
        })
    }

    pub fn game_service(&self) -> &GameService { &self.games }

    pub fn thought_service(&self) -> &ThoughtService { &self.thoughts }

    pub fn message_audio_store(&self) -> Arc<dyn MessageAudioStore> { self.message_audio_store.clone() }

    pub fn shutdown(&self) { self.games.shutdown(); }
}
