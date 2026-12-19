use agent_knights_core::CoreError;
use agent_knights_mtg::MtgError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SimulatorError {
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error(transparent)]
    Mtg(#[from] MtgError),
}

pub type SimulatorResult<T> = Result<T, SimulatorError>;
