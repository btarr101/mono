//! Builds the roost component's store and broker in-process for the control tower.

use control_tower_core::ControlTowerConfig;
use roost_broker::RoostBroker;
use roost_core::RoostConfig;
use roost_store::SqliteStore;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RoostComponentError {
    #[error("create roost state directory {path}: {source}")]
    CreateStateDir { path: String, source: std::io::Error },
    #[error(transparent)]
    Store(#[from] roost_store::StoreError),
}

pub fn build_roost_broker(config: &ControlTowerConfig) -> Result<RoostBroker, RoostComponentError> {
    if let Some(parent) = config
        .roost_state_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|source| RoostComponentError::CreateStateDir {
            path: parent.display().to_string(),
            source,
        })?;
    }

    let store = SqliteStore::open(&config.roost_state_path)?;
    let roost_config = RoostConfig {
        roles_dir: config.roost_roles_dir.clone(),
        max_hops: config.max_hops,
        token_idle_timeout_secs: config.token_idle_timeout_secs,
    };
    Ok(RoostBroker::new(store, roost_config))
}
