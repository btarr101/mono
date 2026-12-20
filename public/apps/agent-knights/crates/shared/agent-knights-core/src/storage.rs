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

pub trait GameStore: Send + Sync {
    fn save_game(&self, record: &GameRecord) -> Result<(), CoreError>;

    fn update_game_metadata(&self, metadata: &GameMetadata) -> Result<(), CoreError>;

    fn append_game_action(&self, action: &CommittedGameAction) -> Result<(), CoreError>;

    fn game_actions(&self, game_id: GameId) -> Result<Vec<CommittedGameAction>, CoreError>;

    /// Remove a single committed action (legacy recovery of a trailing rejected action).
    fn remove_game_action(&self, game_id: GameId, action_id: GameActionId) -> Result<(), CoreError>;

    fn game_record(&self, game_id: GameId) -> Result<Option<GameRecord>, CoreError>;

    fn games_page(&self, page: ListGamesRequest) -> Result<GameListPage, CoreError>;
}

pub trait ThoughtStore: Send + Sync {
    fn append_thought(&self, thought: &Thought) -> Result<(), CoreError>;

    fn thought_page(&self, scope: SeatScope, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError>;
}

pub trait MessageStore: Send + Sync {
    fn append_message(&self, message: &GameMessage) -> Result<(), CoreError>;

    fn messages_for_game(&self, game_id: GameId) -> Result<Vec<GameMessage>, CoreError>;

    fn message_page(&self, game_id: GameId, page: MessagePageRequest) -> Result<MessagePage, CoreError>;
}
