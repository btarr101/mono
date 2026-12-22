use agent_knights_core::{CoreError, GameActionKind};
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum InvalidActionReason {
    #[error("priority action requires a priority context")]
    MissingPriorityContext,
    #[error("priority action index {0} is out of range")]
    PriorityActionOutOfRange(usize),
    #[error("pass_until requires a priority context")]
    MissingPassUntilContext,
    #[error("unknown color '{0}'")]
    UnknownColor(String),
    #[error("counter allocation requires a counters context")]
    MissingCountersContext,
    #[error("counter index {0} is out of range")]
    CounterIndexOutOfRange(usize),
    #[error("mana payment requires a mana payment context")]
    MissingManaPaymentContext,
    #[error("mana payment plan is not payable")]
    ManaPaymentNotPayable,
    #[error("activate mana payment requires source and ability_index")]
    MissingManaActivation,
    #[error("seat {0} exceeds engine player range")]
    SeatOutOfRange(usize),
}

#[derive(Clone, Debug, Error)]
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
    InvalidAction(InvalidActionReason),
    #[error("action kind mismatch: expected {expected:?}, got {actual:?}")]
    ActionKindMismatch {
        expected: GameActionKind,
        actual: GameActionKind,
    },
    #[error("engine session closed")]
    EngineClosed,
    #[error("replay log error: {0}")]
    ReplayLog(String),
    #[error("replay divergence at action {index}: {reason}")]
    ReplayDivergence { index: usize, reason: String },
    #[error("replay log has {remaining} unused action(s)")]
    ReplayUnusedActions { remaining: usize },
    #[error("I/O error: {0}")]
    Io(String),
    #[error(transparent)]
    Core(#[from] CoreError),
}

pub type MtgResult<T> = Result<T, MtgError>;
