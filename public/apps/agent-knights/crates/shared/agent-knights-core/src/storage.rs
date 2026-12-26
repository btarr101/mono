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

#[derive(Clone, Debug, PartialEq)]
pub struct GameRecord {
    pub metadata: GameMetadata,
    pub setup: GameSetup,
}

#[async_trait]
pub trait GameStore: Send + Sync {
    async fn save_game(&self, record: &GameRecord) -> Result<(), CoreError>;

    async fn update_game_metadata(&self, metadata: &GameMetadata) -> Result<(), CoreError>;

    async fn update_game_setup(&self, game_id: GameId, setup: &GameSetup) -> Result<(), CoreError>;

    async fn append_game_action(&self, action: &CommittedGameAction) -> Result<(), CoreError>;

    async fn game_actions(&self, game_id: GameId) -> Result<Vec<CommittedGameAction>, CoreError>;

    /// Remove a single committed action (legacy recovery of a trailing rejected action).
    async fn remove_game_action(&self, game_id: GameId, action_id: GameActionId) -> Result<(), CoreError>;

    async fn game_record(&self, game_id: GameId) -> Result<Option<GameRecord>, CoreError>;

    async fn games_page(&self, page: ListGamesRequest) -> Result<GameListPage, CoreError>;
}

/// Outcome of [`ThoughtStore::record_thought`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThoughtRecordOutcome {
    /// The store committed both the thought row and its `ThoughtRecorded`
    /// timeline event together.
    Recorded,
    /// The store persisted only the thought row; the caller must still append
    /// the timeline event to its configured timeline.
    ThoughtOnly,
}

#[async_trait]
pub trait ThoughtStore: Send + Sync {
    async fn append_thought(&self, thought: &Thought) -> Result<(), CoreError>;

    /// Record a thought and its `ThoughtRecorded` timeline event. Stores that
    /// own both the thought table and the timeline override this to commit
    /// both writes in one transaction; the default persists only the thought
    /// row and leaves the timeline append to the caller.
    async fn record_thought(&self, thought: &Thought) -> Result<ThoughtRecordOutcome, CoreError> {
        self.append_thought(thought).await?;
        Ok(ThoughtRecordOutcome::ThoughtOnly)
    }

    async fn thought_page(&self, scope: SeatScope, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError>;
}

#[async_trait]
pub trait MessageStore: Send + Sync {
    async fn append_message(&self, message: &GameMessage) -> Result<(), CoreError>;

    async fn messages_for_game(&self, game_id: GameId) -> Result<Vec<GameMessage>, CoreError>;

    async fn message_page(&self, game_id: GameId, page: MessagePageRequest) -> Result<MessagePage, CoreError>;
}

/// A synthesized narration clip cached by content + voice. The key derives from
/// the adapter, voice profile and normalized text, so identical speech is only
/// synthesized once across messages, games, replays and renders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedMessageAudio {
    pub cache_key: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
    /// When this clip was synthesized; the TTS service uses it to expire and
    /// re-synthesize cold requests once the configured cache TTL elapses.
    pub created_at: DateTime<Utc>,
}

#[async_trait]
pub trait MessageAudioStore: Send + Sync {
    async fn message_audio(&self, cache_key: &str) -> Result<Option<CachedMessageAudio>, CoreError>;

    async fn store_message_audio(&self, audio: &CachedMessageAudio) -> Result<(), CoreError>;
}
