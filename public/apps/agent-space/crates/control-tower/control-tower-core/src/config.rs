use std::path::PathBuf;

pub use roost_core::DEFAULT_MAX_HOPS as DEFAULT_ROOST_MAX_HOPS;

#[derive(Clone, Debug)]
pub struct ControlTowerConfig {
    pub roost_state_path: PathBuf,
    pub roost_roles_dir: PathBuf,
    pub max_hops: u32,
    pub web_addr: String,
    pub server_info_path: PathBuf,
}

impl Default for ControlTowerConfig {
    fn default() -> Self {
        Self {
            roost_state_path: PathBuf::from(".roost/roost.sqlite3"),
            roost_roles_dir: PathBuf::from(".roost/roles"),
            max_hops: DEFAULT_ROOST_MAX_HOPS,
            web_addr: "127.0.0.1:0".to_owned(),
            server_info_path: PathBuf::from(".control-tower/server.json"),
        }
    }
}
