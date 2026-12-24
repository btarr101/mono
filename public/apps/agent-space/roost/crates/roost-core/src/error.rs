use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid role name {0:?} (use 1-64 ascii letters, digits, '-' or '_')")]
    InvalidRoleName(String),
}
