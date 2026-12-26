use std::fmt::{self, Display, Formatter};

use agent_knights_agent_tools::AgentToolError;
use agent_knights_game::GameError;

#[derive(Debug)]
pub enum AgentError {
    Config(String),
    Provider(String),
    Tool(AgentToolError),
    Game(GameError),
}

impl Display for AgentError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            AgentError::Config(message) => write!(formatter, "agent config error: {message}"),
            AgentError::Provider(message) => write!(formatter, "agent provider error: {message}"),
            AgentError::Tool(error) => write!(formatter, "{error}"),
            AgentError::Game(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for AgentError {}

impl From<AgentToolError> for AgentError {
    fn from(error: AgentToolError) -> Self { AgentError::Tool(error) }
}

impl From<GameError> for AgentError {
    fn from(error: GameError) -> Self { AgentError::Game(error) }
}
