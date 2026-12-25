use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid author {0:?} (use 1-64 ascii letters, digits, '-', '_', '.' or ':')")]
    InvalidAuthor(String),
    #[error("invalid role {0:?} (use 1-64 ascii letters, digits, '-' or '_')")]
    InvalidRole(String),
    #[error("{field} is empty or longer than {max} bytes")]
    InvalidText { field: &'static str, max: usize },
    #[error("invalid reaction {0:?} (unsupported emoji)")]
    InvalidReaction(String),
}
