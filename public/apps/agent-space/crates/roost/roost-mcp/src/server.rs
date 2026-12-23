use rmcp::{
    ServerHandler,
    handler::server::wrapper::Parameters,
    model::{Implementation, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
};
use roost_broker::prelude::*;
use serde::Serialize;

use crate::dto::*;

const SERVER_INSTRUCTIONS: &str = include_str!("../prompts/server-instructions.md");

#[derive(Clone)]
pub struct RoostMcpServer {
    broker: RoostBroker,
}

fn to_json<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| format!("encode response: {error}"))
}

#[tool_router]
impl RoostMcpServer {
    pub fn new(broker: RoostBroker) -> Self {
        Self { broker }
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
}

#[tool_handler]
impl ServerHandler for RoostMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("roost", env!("CARGO_PKG_VERSION")))
            .with_instructions(SERVER_INSTRUCTIONS.to_string())
    }
}
