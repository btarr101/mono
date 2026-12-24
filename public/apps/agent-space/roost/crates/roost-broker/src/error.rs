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
    #[error("unknown agent {0}")]
    UnknownAgent(String),
    #[error("agent {0} already exists")]
    AgentExists(String),
    #[error("role {0}")]
    RoleInUse(String),
    #[error(transparent)]
    ThreadHost(#[from] ThreadHostError),
}
