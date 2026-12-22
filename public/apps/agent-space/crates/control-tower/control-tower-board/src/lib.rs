//! Builds the message board component's store and broker in-process for the control tower.

use board_broker::BoardBroker;
use board_store::BoardStore;
use control_tower_core::ControlTowerConfig;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BoardComponentError {
    #[error("create board state directory {path}: {source}")]
    CreateStateDir { path: String, source: std::io::Error },
    #[error(transparent)]
    Store(#[from] board_store::StoreError),
}

pub fn build_board_broker(config: &ControlTowerConfig) -> Result<BoardBroker, BoardComponentError> {
    if let Some(parent) = config
        .board_state_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|source| BoardComponentError::CreateStateDir {
            path: parent.display().to_string(),
            source,
        })?;
    }

    let store = BoardStore::open(&config.board_state_path)?;
    Ok(BoardBroker::new(store))
}
