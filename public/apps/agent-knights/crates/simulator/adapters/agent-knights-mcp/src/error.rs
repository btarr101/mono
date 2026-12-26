use std::fmt::{self, Display, Formatter};

use agent_knights_core::{ActionRejection, CoreError};
use agent_knights_game::GameError;
use agent_knights_mtg::CardIndexError;
use agent_knights_wire::{CreateGameRequestError, TokenLeakError};
use rmcp::{
    ErrorData,
    handler::server::tool::IntoCallToolResult,
    model::{CallToolResponse, CallToolResult, ContentBlock},
};

use crate::auth::AdminAuthError;

/// Typed tool error that keeps the core/game distinction for callers and
/// Display, instead of flattening everything through `to_string()`.
#[derive(Debug)]
pub enum ToolError {
    Auth(AdminAuthError),
    TokenLeak(TokenLeakError),
    InvalidRequest(String),
    Core(CoreError),
    Game(GameError),
    ActionRejected { rejection: ActionRejection, retry: String },
    CardSearch(String),
    Encode(String),
}

impl ToolError {
    pub fn invalid(message: impl Into<String>) -> Self { ToolError::InvalidRequest(message.into()) }
}

impl Display for ToolError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            ToolError::Auth(error) => write!(formatter, "{error}"),
            ToolError::TokenLeak(error) => write!(formatter, "{error}"),
            ToolError::InvalidRequest(message) => formatter.write_str(message),
            ToolError::Core(error) => write!(formatter, "{error}"),
            ToolError::Game(error) => write!(formatter, "{error}"),
            ToolError::ActionRejected { rejection, retry } => {
                write!(
                    formatter,
                    "{rejection}; the pending action remains open. Submit a corrected action against: {retry}"
                )
            }
            ToolError::CardSearch(message) => formatter.write_str(message),
            ToolError::Encode(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for ToolError {}

impl From<AdminAuthError> for ToolError {
    fn from(error: AdminAuthError) -> Self { ToolError::Auth(error) }
}

impl From<TokenLeakError> for ToolError {
    fn from(error: TokenLeakError) -> Self { ToolError::TokenLeak(error) }
}

impl From<CoreError> for ToolError {
    fn from(error: CoreError) -> Self { ToolError::Core(error) }
}

impl From<GameError> for ToolError {
    fn from(error: GameError) -> Self { ToolError::Game(error) }
}

impl From<CreateGameRequestError> for ToolError {
    fn from(error: CreateGameRequestError) -> Self { ToolError::InvalidRequest(error.to_string()) }
}

impl From<CardIndexError> for ToolError {
    fn from(error: CardIndexError) -> Self { ToolError::CardSearch(error.to_string()) }
}

impl IntoCallToolResult for ToolError {
    fn into_call_tool_result(self) -> Result<CallToolResponse, ErrorData> {
        Ok(CallToolResult::error(vec![ContentBlock::text(self.to_string())]).into())
    }
}
