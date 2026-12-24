use std::sync::Arc;

use rmcp::{
    ServerHandler,
    handler::server::wrapper::Parameters,
    model::{Implementation, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
};
use roost_broker::prelude::*;
use roost_core::prelude::*;
use serde::Serialize;

use crate::dto::*;

const SERVER_INSTRUCTIONS: &str = include_str!("../prompts/server-instructions.md");

#[derive(Clone)]
pub struct RoostMcpServer {
    orchestrator: Arc<AgentOrchestrator>,
}

fn to_json<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| format!("encode response: {error}"))
}

#[tool_router]
impl RoostMcpServer {
    pub fn new(orchestrator: Arc<AgentOrchestrator>) -> Self {
        Self { orchestrator }
    }

    #[tool(
        description = "[roost] Create a managed agent bound to a native Zed thread. Roles are one-to-one with agents. autostart creates the thread immediately; otherwise the thread is created on demand from the first notification."
    )]
    pub async fn create_agent(&self, Parameters(request): Parameters<CreateAgentRequest>) -> Result<String, String> {
        let status = self
            .orchestrator
            .create_agent(CreateAgent {
                id: request.id,
                display_name: request.display_name,
                role: request.role,
                instructions: request.instructions,
                workspace: request.workspace,
                profile: request.profile,
                model: request.model,
                autostart: request.autostart.unwrap_or(false),
            })
            .await
            .map_err(|error| error.to_string())?;
        to_json(&status)
    }

    #[tool(description = "[roost] List managed agents with their role, Zed thread binding, derived runtime state, and queue depth.")]
    pub async fn list_managed_agents(
        &self,
        Parameters(_request): Parameters<ListManagedAgentsRequest>,
    ) -> Result<String, String> {
        let agents = self.orchestrator.statuses().map_err(|error| error.to_string())?;
        to_json(&ListManagedAgentsResponse { agents })
    }

    #[tool(description = "[roost] Start or resume a managed agent, creating its Zed thread if needed.")]
    pub async fn start_agent(&self, Parameters(request): Parameters<AgentIdRequest>) -> Result<String, String> {
        let status = self
            .orchestrator
            .start_agent(&request.id)
            .await
            .map_err(|error| error.to_string())?;
        to_json(&status)
    }

    #[tool(
        description = "[roost] Stop dispatching notifications to a managed agent. Queued notifications remain until it is started again."
    )]
    pub async fn stop_agent(&self, Parameters(request): Parameters<AgentIdRequest>) -> Result<String, String> {
        let status = self.orchestrator.stop_agent(&request.id).map_err(|error| error.to_string())?;
        to_json(&status)
    }

    #[tool(
        description = "[roost] Remove a managed agent and drop its queued notifications. Its Zed thread transcript is left untouched."
    )]
    pub async fn remove_agent(&self, Parameters(request): Parameters<AgentIdRequest>) -> Result<String, String> {
        let removed = self
            .orchestrator
            .remove_agent(&request.id)
            .map_err(|error| error.to_string())?;
        to_json(&serde_json::json!({ "removed": removed }))
    }

    #[tool(
        description = "[roost] Queue a notification/prompt for a managed agent by agent id or role. Delivery is asynchronous and coalesces while the agent is busy."
    )]
    pub async fn send_to_agent(&self, Parameters(request): Parameters<SendToAgentRequest>) -> Result<String, String> {
        let source = request.source.unwrap_or_else(|| "human".to_owned());
        let kind = request.kind.unwrap_or_else(|| "message".to_owned());
        let title = request
            .subject
            .filter(|subject| !subject.trim().is_empty())
            .unwrap_or_else(|| format!("message from {source}"));
        let result = self
            .orchestrator
            .notify(NewNotification {
                agent_id: request.to,
                source,
                kind,
                title,
                body: request.body,
                payload: request.payload.unwrap_or(serde_json::Value::Null),
                coalesce_key: request.coalesce_key,
                dedupe_key: request.dedupe_key,
            })
            .await
            .map_err(|error| error.to_string())?;
        to_json(&result)
    }

    #[tool(description = "[roost] Read an agent's recent notifications and delivery batches without changing delivery state.")]
    pub async fn read_notifications(&self, Parameters(request): Parameters<ReadNotificationsRequest>) -> Result<String, String> {
        let limit = request.limit.unwrap_or(DEFAULT_READ_LIMIT);
        let agent = self
            .orchestrator
            .resolve_agent(&request.agent)
            .map_err(|error| error.to_string())?;
        let notifications = self
            .orchestrator
            .notifications(&agent.id, limit)
            .map_err(|error| error.to_string())?;
        let batches = self.orchestrator.batches(&agent.id, limit).map_err(|error| error.to_string())?;
        to_json(&ReadNotificationsResponse { notifications, batches })
    }
}

#[tool_handler]
impl ServerHandler for RoostMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("roost", env!("CARGO_PKG_VERSION")))
            .with_instructions(SERVER_INSTRUCTIONS.to_string())
    }
}

/// Tool definitions published by the Roost MCP server, without a plugin namespace prefix.
pub fn tool_descriptors() -> Vec<rmcp::model::Tool> {
    RoostMcpServer::tool_router().list_all()
}
