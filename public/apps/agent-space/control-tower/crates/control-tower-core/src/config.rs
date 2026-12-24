use std::path::PathBuf;

pub use roost_core::{
    DEFAULT_MAX_HOPS as DEFAULT_ROOST_MAX_HOPS, DEFAULT_TOKEN_IDLE_TIMEOUT_SECS as DEFAULT_ROOST_TOKEN_IDLE_TIMEOUT_SECS,
};

#[derive(Clone, Debug)]
pub struct ControlTowerConfig {
    pub roost_state_path: PathBuf,
    pub roost_roles_dir: PathBuf,
    pub message_board_state_path: PathBuf,
    pub max_hops: u32,
    pub token_idle_timeout_secs: u64,
    pub web_addr: String,
    pub server_info_path: PathBuf,
}

impl Default for ControlTowerConfig {
    fn default() -> Self {
        Self {
            roost_state_path: PathBuf::from(".roost/roost.sqlite3"),
            roost_roles_dir: PathBuf::from(".roost/roles"),
            message_board_state_path: PathBuf::from(".roost/message-board.sqlite3"),
            max_hops: DEFAULT_ROOST_MAX_HOPS,
            token_idle_timeout_secs: DEFAULT_ROOST_TOKEN_IDLE_TIMEOUT_SECS,
            web_addr: "127.0.0.1:8787".to_owned(),
            server_info_path: PathBuf::from(".control-tower/server.json"),
        }
    }
}
