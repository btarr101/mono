use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::{
    actions::GameActionPayload,
    error::CoreError,
    history::{Thought, ThoughtPage},
    ids::{GameActionId, GameId, SeatId},
    messaging::{GameMessage, MessagePage},
    metadata::{GameListPage, GameMetadata},
    pagination::{ListGamesRequest, MessagePageRequest, ThoughtPageRequest},
    scope::SeatScope,
    setup::{GameSetup, PriorityPromptPolicy, SimulatorRevision},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommittedGameAction {
    pub game_id: GameId,
    pub action_id: GameActionId,
    pub seat: SeatId,
    pub payload: GameActionPayload,
    pub committed_at: DateTime<Utc>,
    /// Simulator bridge revision that produced this action; `None` for logs
    /// written before revision tracking.
    pub simulator_revision: Option<SimulatorRevision>,
    /// Prompt policy active when this action was accepted; `None` for old logs.
    pub priority_prompt_policy: Option<PriorityPromptPolicy>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameRecord {
    pub metadata: GameMetadata,
    pub setup: GameSetup,
}

#[async_trait]
pub trait GameStore: Send + Sync {
    async fn save_game(&self, record: &GameRecord) -> Result<(), CoreError>;

    async fn update_game_metadata(&self, metadata: &GameMetadata) -> Result<(), CoreError>;

    async fn append_game_action(&self, action: &CommittedGameAction) -> Result<(), CoreError>;

    async fn game_actions(&self, game_id: GameId) -> Result<Vec<CommittedGameAction>, CoreError>;

    /// Remove a single committed action (legacy recovery of a trailing rejected action).
    async fn remove_game_action(&self, game_id: GameId, action_id: GameActionId) -> Result<(), CoreError>;

    async fn game_record(&self, game_id: GameId) -> Result<Option<GameRecord>, CoreError>;

    async fn games_page(&self, page: ListGamesRequest) -> Result<GameListPage, CoreError>;
}

#[async_trait]
pub trait ThoughtStore: Send + Sync {
    async fn append_thought(&self, thought: &Thought) -> Result<(), CoreError>;

    async fn thought_page(&self, scope: SeatScope, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError>;
}

#[async_trait]
pub trait MessageStore: Send + Sync {
    async fn append_message(&self, message: &GameMessage) -> Result<(), CoreError>;

    async fn messages_for_game(&self, game_id: GameId) -> Result<Vec<GameMessage>, CoreError>;

    async fn message_page(&self, game_id: GameId, page: MessagePageRequest) -> Result<MessagePage, CoreError>;
}
