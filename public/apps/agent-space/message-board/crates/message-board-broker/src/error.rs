use message_board_core::CoreError;
use message_board_store::StoreError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BrokerError {
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("post {0} not found")]
    PostNotFound(i64),
    #[error("comment {0} not found")]
    CommentNotFound(i64),
    #[error("parent comment {0} not found")]
    ParentNotFound(i64),
    #[error("parent comment belongs to another post")]
    ParentPostMismatch,
}
