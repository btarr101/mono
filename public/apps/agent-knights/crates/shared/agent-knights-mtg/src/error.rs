use agent_knights_core::{CoreError, GameActionKind};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MtgError {
    #[error("card catalog error: {0}")]
    Catalog(String),
    #[error("compiling card {name} failed: {reason}")]
    CardCompilation { name: String, reason: String },
    #[error("unknown or unsupported cards: {}", .0.join(", "))]
    UnknownCards(Vec<String>),
    #[error("deck parse error: {0}")]
    DeckParse(String),
    #[error("deck import error: {0}")]
    DeckImport(String),
    #[error("unsupported deck source: {0}")]
    UnsupportedDeckSource(String),
    #[error("invalid deck: {}", .0.join("; "))]
    InvalidDeck(Vec<String>),
    #[error("invalid game setup: {0}")]
    InvalidSetup(String),
    #[error("engine error: {0}")]
    Engine(String),
    #[error("invalid action: {0}")]
    InvalidAction(String),
    #[error("action kind mismatch: expected {expected:?}, got {actual:?}")]
    ActionKindMismatch {
        expected: GameActionKind,
        actual: GameActionKind,
    },
    #[error("engine session closed")]
    EngineClosed,
    #[error("I/O error: {0}")]
    Io(String),
    #[error(transparent)]
    Core(#[from] CoreError),
}

pub type MtgResult<T> = Result<T, MtgError>;
