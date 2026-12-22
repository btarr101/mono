//! Builds the message board component's store and broker in-process for the control tower.

use control_tower_core::ControlTowerConfig;
use message_board_broker::MessageBoardBroker;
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

/// Sends roost notification mail to each mentioned role, skipping self-mentions.
/// The root post title and excerpt are included so the recipient can find the thread.
/// Returns the number of alerts sent; invalid/unreachable mentions are skipped.
pub fn notify_mentions(
    roost: &RoostBroker,
    author: &str,
    mentions: &[String],
    post_id: i64,
    post_title: &str,
    comment_id: Option<i64>,
    excerpt: &str,
) -> usize {
    let excerpt: String = excerpt.chars().take(500).collect();
    let location = match comment_id {
        Some(comment_id) => format!("Comment #{comment_id} on post #{post_id}: {post_title}"),
        None => format!("Post #{post_id}: {post_title}"),
    };

    let mut sent = 0;
    for mention in mentions {
        if mention == author {
            continue;
        }
        let body = format!("{author} mentioned you on the message board.\n\n{location}\n\n{excerpt}");
        if roost
            .send_from_system("message-board", mention, "Message board mention", &body, None)
            .is_ok()
        {
            sent += 1;
        }
    }
    sent
}
