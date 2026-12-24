use roost_broker::prelude::*;
use roost_core::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct AssumeRoleRequest {
    pub role: String,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct WaitForMessagesRequest {
    pub token: String,
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct SendMessageRequest {
    pub token: String,
    pub to: String,
    pub subject: Option<String>,
    pub body: String,
    pub reply_to: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct AckRequest {
    pub token: String,
    pub ids: Vec<i64>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct ReadMessagesRequest {
    pub token: String,
    pub since_id: Option<i64>,
    pub limit: Option<u32>,
    pub query: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct ReleaseRoleRequest {
    pub token: String,
}

#[derive(Debug, Default, Deserialize, JsonSchema, Serialize)]
pub struct ListAgentsRequest {}

#[derive(Debug, Serialize)]
pub struct AssumeRoleResponse {
    pub role: String,
    pub token: String,
    pub charter: String,
    pub unread_count: u32,
}

impl From<AssumeRoleResult> for AssumeRoleResponse {
    fn from(result: AssumeRoleResult) -> Self {
        Self {
            role: result.role,
            token: result.token,
            charter: result.charter,
            unread_count: result.unread_count,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct WaitForMessagesResponse {
    pub status: &'static str,
    pub messages: Vec<Message>,
    pub next_step: &'static str,
}

impl From<WaitOutcome> for WaitForMessagesResponse {
    fn from(outcome: WaitOutcome) -> Self {
        match outcome {
            WaitOutcome::Messages(messages) => Self {
                status: "messages",
                messages,
                next_step: "Handle every message, ack it, reply if needed, then call wait_for_messages again with the same token.",
            },
            WaitOutcome::Timeout => Self {
                status: "timeout",
                messages: Vec::new(),
                next_step: "No mail. Call wait_for_messages again immediately with the same token.",
            },
            WaitOutcome::Revoked => Self {
                status: "revoked",
                messages: Vec::new(),
                next_step: "You are no longer the active host for this role. Stop and tell the human.",
            },
        }
    }
}

#[derive(Debug, Serialize)]
pub struct SendMessageResponse {
    pub id: i64,
    pub hop: u32,
    pub needs_human: bool,
}

impl From<SendResult> for SendMessageResponse {
    fn from(result: SendResult) -> Self {
        Self {
            id: result.id,
            hop: result.hop,
            needs_human: result.needs_human,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AckResponse {
    pub acked: u32,
}

#[derive(Debug, Serialize)]
pub struct ReadMessagesResponse {
    pub messages: Vec<MailboxEntry>,
}

#[derive(Debug, Serialize)]
pub struct ReleaseRoleResponse {
    pub released: bool,
}

#[derive(Debug, Serialize)]
pub struct AgentStatusDto {
    pub role: String,
    pub online: bool,
    pub gone_for_seconds: Option<u64>,
    pub unread: u32,
    pub in_flight: u32,
    pub needs_human: u32,
}

impl From<AgentStatus> for AgentStatusDto {
    fn from(status: AgentStatus) -> Self {
        Self {
            role: status.role,
            online: status.online,
            gone_for_seconds: status.gone_for_seconds,
            unread: status.unread,
            in_flight: status.in_flight,
            needs_human: status.needs_human,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ListAgentsResponse {
    pub agents: Vec<AgentStatusDto>,
}

#[derive(Debug, Default, Deserialize, JsonSchema, Serialize)]
pub struct ListRolesRequest {}

#[derive(Debug, Serialize)]
pub struct RoleInfoDto {
    pub role: String,
    pub has_charter: bool,
    pub online: bool,
    pub unread: u32,
    pub in_flight: u32,
    pub needs_human: u32,
}

impl From<RoleInfo> for RoleInfoDto {
    fn from(info: RoleInfo) -> Self {
        Self {
            role: info.role,
            has_charter: info.has_charter,
            online: info.online,
            unread: info.unread,
            in_flight: info.in_flight,
            needs_human: info.needs_human,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ListRolesResponse {
    pub roles: Vec<RoleInfoDto>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct CreateAgentRequest {
    pub id: String,
    pub display_name: Option<String>,
    pub role: Option<String>,
    pub instructions: Option<String>,
    pub workspace: Option<String>,
    pub profile: Option<String>,
    pub model: Option<String>,
    pub autostart: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct AgentIdRequest {
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct SendToAgentRequest {
    pub to: String,
    pub subject: Option<String>,
    pub body: String,
    pub source: Option<String>,
    pub kind: Option<String>,
    pub payload: Option<serde_json::Value>,
    pub coalesce_key: Option<String>,
    pub dedupe_key: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct ReadNotificationsRequest {
    pub agent: String,
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct ListManagedAgentsResponse {
    pub agents: Vec<ManagedAgentStatus>,
}

#[derive(Debug, Serialize)]
pub struct ReadNotificationsResponse {
    pub notifications: Vec<Notification>,
    pub batches: Vec<DeliveryBatch>,
}
