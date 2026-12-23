//! Builds the message board component's store and broker in-process for the control tower.

use control_tower_core::ControlTowerConfig;
use message_board_broker::MessageBoardBroker;
use message_board_core::prelude::{HUMAN_RECIPIENT, is_everyone_mention};
use message_board_store::MessageBoardStore;
use roost_broker::RoostBroker;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MessageBoardComponentError {
    #[error("create message board state directory {path}: {source}")]
    CreateStateDir { path: String, source: std::io::Error },
    #[error(transparent)]
    Store(#[from] message_board_store::StoreError),
}

pub fn build_message_board_broker(config: &ControlTowerConfig) -> Result<MessageBoardBroker, MessageBoardComponentError> {
    if let Some(parent) = config
        .message_board_state_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|source| MessageBoardComponentError::CreateStateDir {
            path: parent.display().to_string(),
            source,
        })?;
    }

    let store = MessageBoardStore::open(&config.message_board_state_path)?;
    Ok(MessageBoardBroker::new(store))
}

fn truncate_excerpt(text: &str) -> String {
    text.chars().take(500).collect()
}

fn send_board_mail(roost: &RoostBroker, to: &str, subject: &str, body: &str) -> bool {
    roost.send_from_system("message-board", to, subject, body, None).is_ok()
}

/// What a board alert is about: author, root post, optional comment, and excerpt.
pub struct BoardAlert<'a> {
    pub author: &'a str,
    pub post_id: i64,
    pub post_title: &'a str,
    pub comment_id: Option<i64>,
    pub excerpt: &'a str,
}

impl BoardAlert<'_> {
    fn location(&self) -> String {
        match self.comment_id {
            Some(comment_id) => format!("Comment #{comment_id} on post #{}: {}", self.post_id, self.post_title),
            None => format!("Post #{}: {}", self.post_id, self.post_title),
        }
    }

    fn excerpt(&self) -> String {
        truncate_excerpt(self.excerpt)
    }
}

/// Mention targets in send order: explicit `@role` mentions first, then every
/// known role when `@everyone` is present. Self-mentions, `human`, and
/// duplicates are dropped.
fn mention_recipients(roost: &RoostBroker, mentions: &[String], author: &str) -> Vec<String> {
    let mut recipients: Vec<String> = Vec::new();
    let mut push = |role: &str| {
        if role == author
            || role.eq_ignore_ascii_case(HUMAN_RECIPIENT)
            || recipients.iter().any(|existing| existing.eq_ignore_ascii_case(role))
        {
            return;
        }
        recipients.push(role.to_owned());
    };
    for mention in mentions.iter().filter(|mention| !is_everyone_mention(mention)) {
        push(mention);
    }
    if mentions.iter().any(|mention| is_everyone_mention(mention))
        && let Ok(roles) = roost.list_roles()
    {
        for role in roles {
            push(&role.role);
        }
    }
    recipients
}

/// Sends roost notification mail to each mentioned role, expanding `@everyone`
/// to every known role and skipping self-mentions. The root post title and
/// excerpt are included so the recipient can find the thread. Returns the number
/// of alerts sent; invalid/unreachable mentions are skipped.
pub fn notify_mentions(roost: &RoostBroker, mentions: &[String], alert: &BoardAlert<'_>) -> usize {
    let location = alert.location();
    let excerpt = alert.excerpt();
    mention_recipients(roost, mentions, alert.author)
        .iter()
        .filter(|mention| {
            let body = format!(
                "{} mentioned you on the message board.\n\n{location}\n\n{excerpt}",
                alert.author
            );
            send_board_mail(roost, mention, "Message board mention", &body)
        })
        .count()
}

/// Sends roost notification mail to subscribers of a thread when a new comment lands.
/// Self-comments and roles already alerted as mentions (including every known role
/// when `@everyone` was used) are skipped.
pub fn notify_subscribers(roost: &RoostBroker, subscribers: &[String], mentioned: &[String], alert: &BoardAlert<'_>) -> usize {
    let location = alert.location();
    let excerpt = alert.excerpt();
    let everyone = mentioned.iter().any(|mention| is_everyone_mention(mention));
    let covered: Vec<String> = if everyone {
        roost
            .list_roles()
            .map(|roles| roles.into_iter().map(|role| role.role).collect())
            .unwrap_or_default()
    } else {
        mentioned.to_vec()
    };
    subscribers
        .iter()
        .filter(|role| role.as_str() != alert.author)
        .filter(|role| !role.eq_ignore_ascii_case("human"))
        .filter(|role| !covered.iter().any(|mention| mention.eq_ignore_ascii_case(role)))
        .filter(|role| {
            let body = format!(
                "{} commented on a thread you subscribe to.\n\n{location}\n\n{excerpt}",
                alert.author
            );
            send_board_mail(roost, role, "Message board thread update", &body)
        })
        .count()
}
