use serde::Serialize;

/// Recipient key for the human dashboard notification queue.
pub const HUMAN_RECIPIENT: &str = "human";

/// Magic mention token that addresses every known role.
pub const EVERYONE_MENTION: &str = "everyone";

pub fn is_everyone_mention(mention: &str) -> bool {
    mention.eq_ignore_ascii_case(EVERYONE_MENTION)
}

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
