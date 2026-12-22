use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::{
    actions::PendingGameAction,
    ids::{GameId, MessageId, MessageRoundId, SeatId, UpdateCursor},
    metadata::{GameMetadata, GameTerminal},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameMessage {
    pub message_id: MessageId,
    pub game_id: GameId,
    pub seat: SeatId,
    pub player_name: String,
    pub text: String,
    pub round: u32,
    pub turn: u32,
    pub phase: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MessageRoundTrigger {
    /// A seat started the window with `send_game_message`.
    #[default]
    Manual,
    TurnStart,
    RoundBoundary,
    SignificantEvent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageRoundView {
    pub round_id: MessageRoundId,
    pub current_responder: SeatId,
    pub last_message_id: MessageId,
    pub expires_at: DateTime<Utc>,
    pub trigger: MessageRoundTrigger,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessagePage {
    pub messages: Vec<GameMessage>,
    pub next: Option<MessageId>,
    pub round: Option<MessageRoundView>,
}

/// Shared update payloads are `Arc`-wrapped so a poll clones cheap handles
/// instead of deep-copying messages, actions, or terminal details per subscriber.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateEvent {
    MessagePosted(Arc<GameMessage>),
    MessagePriority(Arc<MessageRoundView>),
    MessagePriorityExpired {
        round_id: MessageRoundId,
        seat: SeatId,
        message_id: MessageId,
        expires_at: DateTime<Utc>,
    },
    MessageRoundClosed {
        round_id: MessageRoundId,
    },
    GameActionPending(Arc<PendingGameAction>),
    GameFinished(Arc<GameTerminal>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateBatch {
    pub cursor: UpdateCursor,
    pub events: Vec<UpdateEvent>,
    pub metadata: GameMetadata,
}
