//! Builds the message board component's store and broker in-process for the control tower.

use control_tower_core::ControlTowerConfig;
use message_board_broker::MessageBoardBroker;
use message_board_store::MessageBoardStore;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MessageBoardComponentError {
    #[error("create board state directory {path}: {source}")]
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
