use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("lock file: {0}")]
    Io(#[from] std::io::Error),
    #[error("store {0} is already in use by another process")]
    StoreInUse(String),
    #[error("invalid stored batch status {0:?}")]
    InvalidBatchStatus(String),
    #[error("role {0}")]
    RoleInUse(String),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}
