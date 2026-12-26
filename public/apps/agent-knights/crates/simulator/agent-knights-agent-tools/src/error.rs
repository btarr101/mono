use std::fmt::{self, Display, Formatter};

use agent_knights_core::{ActionRejection, CoreError};
use agent_knights_game::GameError;
use agent_knights_mtg::CardIndexError;
use agent_knights_wire::TokenLeakError;

/// Typed tool error that keeps the core/game/auth distinction for callers and
/// Display, instead of flattening everything through `to_string()`.
#[derive(Debug)]
pub enum AgentToolError {
    TokenLeak(TokenLeakError),
    InvalidRequest(String),
    Core(CoreError),
    Game(GameError),
    ActionRejected { rejection: ActionRejection, retry: String },
    CardSearch(String),
}

impl AgentToolError {
    pub fn invalid(message: impl Into<String>) -> Self { AgentToolError::InvalidRequest(message.into()) }
}

impl Display for AgentToolError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            AgentToolError::TokenLeak(error) => write!(formatter, "{error}"),
            AgentToolError::InvalidRequest(message) => formatter.write_str(message),
            AgentToolError::Core(error) => write!(formatter, "{error}"),
            AgentToolError::Game(error) => write!(formatter, "{error}"),
            AgentToolError::ActionRejected { rejection, retry } => {
                write!(
                    formatter,
                    "{rejection}; the pending action remains open. Submit a corrected action against: {retry}"
                )
            }
            AgentToolError::CardSearch(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for AgentToolError {}

impl From<TokenLeakError> for AgentToolError {
    fn from(error: TokenLeakError) -> Self { AgentToolError::TokenLeak(error) }
}

impl From<CoreError> for AgentToolError {
    fn from(error: CoreError) -> Self { AgentToolError::Core(error) }
}

impl From<GameError> for AgentToolError {
    fn from(error: GameError) -> Self { AgentToolError::Game(error) }
}

impl From<CardIndexError> for AgentToolError {
    fn from(error: CardIndexError) -> Self { AgentToolError::CardSearch(error.to_string()) }
}
