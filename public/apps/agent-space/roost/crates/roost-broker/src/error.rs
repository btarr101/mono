use roost_core::CoreError;
use roost_store::StoreError;
use thiserror::Error;

use crate::thread_host::ThreadHostError;

#[derive(Debug, Error)]
pub enum BrokerError {
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("invalid or unknown token")]
    InvalidToken,
    #[error("role {0} token was revoked; call assume_role again")]
    TokenRevoked(String),
    #[error("role {0} already has a parked wait_for_messages call")]
    RoleAlreadyParked(String),
    #[error("tokens may not appear in messages")]
    TokenLeak,
    #[error("sender {0:?} is invalid or collides with a role")]
    InvalidSender(String),
    #[error("{field} is {bytes} bytes; max is {max} bytes")]
    MessageTooLong { field: &'static str, bytes: usize, max: usize },
    #[error("reply_to message {0} not found for this role")]
    ReplyTargetNotFound(i64),
    #[error("unknown agent {0}")]
    UnknownAgent(String),
    #[error("agent {0} already exists")]
    AgentExists(String),
    #[error(transparent)]
    ThreadHost(#[from] ThreadHostError),
}
