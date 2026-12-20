use agent_knights_core::CoreError;
use agent_knights_mtg::MtgError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GameError {
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error(transparent)]
    Mtg(#[from] MtgError),
    #[error("engine error: {0}")]
    Engine(String),
}

pub type GameResult<T> = Result<T, GameError>;
