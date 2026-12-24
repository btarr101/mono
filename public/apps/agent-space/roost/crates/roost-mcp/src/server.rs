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
    broker: RoostBroker,
    orchestrator: Option<Arc<AgentOrchestrator>>,
}

fn to_json<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| format!("encode response: {error}"))
}

#[tool_router]
impl RoostMcpServer {
    pub fn new(broker: RoostBroker) -> Self {
        Self {
            broker,
            orchestrator: None,
        }
    }

    pub fn with_orchestrator(broker: RoostBroker, orchestrator: Arc<AgentOrchestrator>) -> Self {
        Self {
            broker,
            orchestrator: Some(orchestrator),
        }
    }

    fn orchestrator(&self) -> Result<&Arc<AgentOrchestrator>, String> {
        self.orchestrator
            .as_ref()
            .ok_or_else(|| "managed agents are not available in this Roost server".to_owned())
    }

    #[tool(
        description = "Claim or take over a role. Revokes the previous host's token (its parked wait returns revoked and its unacked mail is requeued). Returns a token and the role charter. When the human tells you to assume a role, call list_roles first and confirm the exact name so a typo doesn't create a new role."
    )]
    pub async fn assume_role(&self, Parameters(request): Parameters<AssumeRoleRequest>) -> Result<String, String> {
        let result = self.broker.assume_role(&request.role).map_err(|error| error.to_string())?;
        to_json(&AssumeRoleResponse::from(result))
    }

    #[tool(
        description = "Sleep until mail arrives for this role. Blocks server-side; returns the unread batch and marks it claimed. timeout_ms omitted or 0 waits indefinitely. After handling and acking the batch, call wait_for_messages again with the same token; never end your turn while responsible for a role."
    )]
    pub async fn wait_for_messages(&self, Parameters(request): Parameters<WaitForMessagesRequest>) -> Result<String, String> {
        let outcome = self
            .broker
            .wait_for_messages(&request.token, request.timeout_ms)
            .await
            .map_err(|error| error.to_string())?;
        to_json(&WaitForMessagesResponse::from(outcome))
    }

    #[tool(
        description = "Send mail to a role (or '*' to broadcast to every known role). Subject is optional. Wakes a parked host. reply_to threads a reply and increments hop; over max_hops mail is held for a human instead of waking. Tokens may not appear in subject or body."
    )]
    pub async fn send_message(&self, Parameters(request): Parameters<SendMessageRequest>) -> Result<String, String> {
        let result = self
            .broker
            .send_message(
                &request.token,
                &request.to,
                request.subject.as_deref().unwrap_or_default(),
                &request.body,
                request.reply_to,
            )
            .map_err(|error| error.to_string())?;
        to_json(&SendMessageResponse::from(result))
    }

    #[tool(description = "Mark claimed messages as handled. Call after processing a wait_for_messages batch.")]
    pub async fn ack(&self, Parameters(request): Parameters<AckRequest>) -> Result<String, String> {
        let acked = self
            .broker
            .ack(&request.token, &request.ids)
            .map_err(|error| error.to_string())?;
        to_json(&AckResponse { acked })
    }

    #[tool(
        description = "Read this role's mail log (including acked and needs_human mail) for catch-up. Does not change delivery state."
    )]
    pub async fn read_messages(&self, Parameters(request): Parameters<ReadMessagesRequest>) -> Result<String, String> {
        let messages = self
            .broker
            .read_messages(&request.token, request.since_id, request.limit, request.query.as_deref())
            .map_err(|error| error.to_string())?;
        to_json(&ReadMessagesResponse { messages })
    }

    #[tool(
        description = "Go off duty without being taken over: revokes your token and stops waiting. Mail for the role waits for the next host."
    )]
    pub async fn release_role(&self, Parameters(request): Parameters<ReleaseRoleRequest>) -> Result<String, String> {
        self.broker.release_role(&request.token).map_err(|error| error.to_string())?;
        to_json(&ReleaseRoleResponse { released: true })
    }

    #[tool(
        description = "List known roles with online (parked) state or seconds gone since unparked, unread, in-flight, and needs_human counts."
    )]
    pub async fn list_agents(&self, Parameters(_request): Parameters<ListAgentsRequest>) -> Result<String, String> {
        let agents = self.broker.list_agents().map_err(|error| error.to_string())?;
        let agents = agents.into_iter().map(AgentStatusDto::from).collect();
        to_json(&ListAgentsResponse { agents })
    }

    #[tool(
        description = "List roles available to assume: charter files in the roles directory plus roles already known to the store, with has_charter, online, unread, in-flight, and needs_human state. Call this before assume_role when the human names a role so typos are caught rather than becoming new roles."
    )]
    pub async fn list_roles(&self, Parameters(_request): Parameters<ListRolesRequest>) -> Result<String, String> {
        let roles = self.broker.list_roles().map_err(|error| error.to_string())?;
        let roles = roles.into_iter().map(RoleInfoDto::from).collect();
        to_json(&ListRolesResponse { roles })
    }

    #[tool(
        description = "[roost] Create a managed agent bound to a native Zed thread. autostart creates the thread immediately; otherwise the thread is created on demand from the first notification."
    )]
    pub async fn create_agent(&self, Parameters(request): Parameters<CreateAgentRequest>) -> Result<String, String> {
        let orchestrator = self.orchestrator()?;
        let status = orchestrator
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

    #[tool(description = "[roost] List managed agents with their Zed thread binding, derived runtime state, and queue depth.")]
    pub async fn list_managed_agents(&self, Parameters(_request): Parameters<ListAgentsRequest>) -> Result<String, String> {
        let agents = self.orchestrator()?.statuses().map_err(|error| error.to_string())?;
        to_json(&ListManagedAgentsResponse { agents })
    }

    #[tool(description = "[roost] Start or resume a managed agent, creating its Zed thread if needed.")]
    pub async fn start_agent(&self, Parameters(request): Parameters<AgentIdRequest>) -> Result<String, String> {
        let status = self
            .orchestrator()?
            .start_agent(&request.id)
            .await
            .map_err(|error| error.to_string())?;
        to_json(&status)
    }

    #[tool(
        description = "[roost] Stop dispatching notifications to a managed agent. Queued notifications remain until it is started again."
    )]
    pub async fn stop_agent(&self, Parameters(request): Parameters<AgentIdRequest>) -> Result<String, String> {
        let status = self
            .orchestrator()?
            .stop_agent(&request.id)
            .map_err(|error| error.to_string())?;
        to_json(&status)
    }

    #[tool(
        description = "[roost] Remove a managed agent and drop its queued notifications. Its Zed thread transcript is left untouched."
    )]
    pub async fn remove_agent(&self, Parameters(request): Parameters<AgentIdRequest>) -> Result<String, String> {
        let removed = self.orchestrator()?.remove_agent(&request.id).map_err(|error| error.to_string())?;
        to_json(&serde_json::json!({ "removed": removed }))
    }

    #[tool(
        description = "[roost] Queue a notification/prompt for a managed agent. Delivery is asynchronous and coalesces while the agent is busy."
    )]
    pub async fn send_to_agent(&self, Parameters(request): Parameters<SendToAgentRequest>) -> Result<String, String> {
        let source = request.source.unwrap_or_else(|| "human".to_owned());
        let kind = request.kind.unwrap_or_else(|| "message".to_owned());
        let title = request
            .subject
            .filter(|subject| !subject.trim().is_empty())
            .unwrap_or_else(|| format!("message from {source}"));
        let result = self
            .orchestrator()?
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
        let orchestrator = self.orchestrator()?;
        let limit = request.limit.unwrap_or(DEFAULT_READ_LIMIT);
        let notifications = orchestrator
            .notifications(&request.agent, limit)
            .map_err(|error| error.to_string())?;
        let batches = orchestrator.batches(&request.agent, limit).map_err(|error| error.to_string())?;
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
