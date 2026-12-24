use roost_broker::prelude::*;
use roost_core::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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

#[derive(Debug, Default, Deserialize, JsonSchema, Serialize)]
pub struct ListManagedAgentsRequest {}

#[derive(Debug, Serialize)]
pub struct ListManagedAgentsResponse {
    pub agents: Vec<ManagedAgentStatus>,
}

#[derive(Debug, Serialize)]
pub struct ReadNotificationsResponse {
    pub notifications: Vec<Notification>,
    pub batches: Vec<DeliveryBatch>,
}
