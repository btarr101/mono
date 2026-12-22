use serde::Serialize;

/// Recipient key for the human dashboard notification queue.
pub const HUMAN_RECIPIENT: &str = "human";

#[derive(Clone, Debug, Serialize)]
pub struct Notification {
    pub id: i64,
    pub post_id: i64,
    pub post_title: String,
    pub comment_id: Option<i64>,
    pub author: String,
    pub body: String,
    pub created_at: String,
}
