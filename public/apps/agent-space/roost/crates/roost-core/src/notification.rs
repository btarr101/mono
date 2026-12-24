use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_NOTIFICATION_TITLE_BYTES: usize = 256;
pub const MAX_NOTIFICATION_BODY_BYTES: usize = 16_384;
pub const MAX_NOTIFICATION_PAYLOAD_BYTES: usize = 16_384;
pub const MAX_COALESCE_KEY_BYTES: usize = 128;
pub const MAX_DEDUPE_KEY_BYTES: usize = 256;
pub const MAX_SOURCE_BYTES: usize = 64;
pub const MAX_KIND_BYTES: usize = 64;
pub const MAX_BATCH_ITEMS: usize = 32;
pub const MAX_BATCH_BODY_BYTES: usize = 16_384;
pub const MAX_NOTIFICATION_ATTEMPTS: u32 = 3;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Notification {
    pub id: i64,
    pub agent_id: String,
    pub source: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub payload: Value,
    pub coalesce_key: Option<String>,
    pub dedupe_key: Option<String>,
    pub attempts: u32,
    pub created_at: String,
}

#[derive(Clone, Debug)]
pub struct NewNotification {
    pub agent_id: String,
    pub source: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub payload: Value,
    pub coalesce_key: Option<String>,
    pub dedupe_key: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchStatus {
    Pending,
    Dispatched,
    Completed,
    Failed,
}

impl BatchStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Dispatched => "dispatched",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "pending" => Some(Self::Pending),
            "dispatched" => Some(Self::Dispatched),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DeliveryBatch {
    pub id: i64,
    pub agent_id: String,
    pub status: BatchStatus,
    pub attempts: u32,
    pub zed_turn_id: Option<String>,
    pub error: Option<String>,
    pub created_at: String,
    pub dispatched_at: Option<String>,
    pub completed_at: Option<String>,
}
