pub use agent_knights_wire::responses::*;
use serde::Serialize;

/// MCP game detail projection: metadata flattened with the sanitized setup.
#[derive(Serialize)]
pub struct GameDetailDto {
    #[serde(flatten)]
    pub metadata: agent_knights_wire::GameMetadataDto,
    pub setup: Option<agent_knights_wire::GameSetupSummaryDto>,
}
