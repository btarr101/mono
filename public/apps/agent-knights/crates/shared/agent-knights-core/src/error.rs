use crate::{
    actions::ActionRejection,
    ids::{GameActionId, GameId, SeatId},
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PaginationError {
    #[error("limit must be greater than zero")]
    ZeroLimit,
    #[error("limit must be at most {max}")]
    LimitTooLarge { max: usize },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    #[error("game {0} was not found")]
    GameNotFound(GameId),
    #[error("game {0} cannot be resumed")]
    GameNotResumable(GameId),
    #[error("game cannot be replayed: {reason}")]
    GameNotReplayable { reason: String },
    #[error("invalid token - copy the seat token or handle verbatim from your seat prompt or the pending action view")]
    InvalidToken,
    #[error("token has expired")]
    ExpiredToken,
    #[error("token scope does not permit this operation")]
    WrongTokenScope,
    #[error("seat {seat} does not hold message priority")]
    NotYourMessagePriority { seat: SeatId },
    #[error("a message priority round is already in progress")]
    MessageRoundBusy,
    #[error("table talk is in progress; wait for the message round to close before taking a game action")]
    TableTalkInProgress,
    #[error("message priority has expired")]
    MessagePriorityExpired,
    #[error("no pending game action")]
    NoPendingGameAction,
    #[error("game action {0} is stale")]
    StaleGameAction(GameActionId),
    #[error("pending game action belongs to another seat (expected {expected}, submitted by {actual})")]
    PendingPlayerMismatch { expected: SeatId, actual: SeatId },
    #[error("invalid game action: {reason}")]
    InvalidGameAction { reason: String },
    #[error("game action rejected: {0}; the pending action remains open for a corrected submission")]
    ActionRejected(ActionRejection),
    #[error("invalid game setup: {reason}")]
    InvalidGameSetup { reason: String },
    #[error("game is finished")]
    GameFinished,
    #[error("invalid pagination request: {0}")]
    InvalidPagination(PaginationError),
    #[error("storage error: {0}")]
    Storage(String),
}
