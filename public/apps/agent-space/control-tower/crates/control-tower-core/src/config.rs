use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct ControlTowerConfig {
    pub roost_state_path: PathBuf,
    pub roost_roles_dir: PathBuf,
    pub message_board_state_path: PathBuf,
    pub web_addr: String,
    pub server_info_path: PathBuf,
}

impl Default for ControlTowerConfig {
    fn default() -> Self {
        Self {
            roost_state_path: PathBuf::from(".roost/roost.sqlite3"),
            roost_roles_dir: PathBuf::from(".roost/roles"),
            message_board_state_path: PathBuf::from(".message-board/message-board.sqlite3"),
            web_addr: "127.0.0.1:8787".to_owned(),
            server_info_path: PathBuf::from(".control-tower/server.json"),
        }
    }
}
