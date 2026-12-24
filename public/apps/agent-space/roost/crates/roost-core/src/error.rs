use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid role name {0:?} (use 1-64 ascii letters, digits, '-' or '_')")]
    InvalidRoleName(String),
    #[error("invalid agent id {0:?} (use 1-64 ascii letters, digits, '-' or '_')")]
    InvalidAgentId(String),
    #[error("{field} is {bytes} bytes; max is {max} bytes")]
    FieldTooLong { field: &'static str, bytes: usize, max: usize },
    #[error("{0} must not be empty")]
    EmptyField(&'static str),
}
