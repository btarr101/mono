use std::path::PathBuf;

pub const DEFAULT_MAX_HOPS: u32 = 6;
pub const DEFAULT_READ_LIMIT: u32 = 50;
pub const MAX_READ_LIMIT: u32 = 200;
pub const MAX_SUBJECT_BYTES: usize = 256;
pub const MAX_BODY_BYTES: usize = 16_384;
pub const MAX_WAIT_TIMEOUT_MS: u64 = 3_600_000;
pub const DEFAULT_TOKEN_IDLE_TIMEOUT_SECS: u64 = 3_600;

#[derive(Clone, Debug)]
pub struct RoostConfig {
    pub roles_dir: PathBuf,
    pub max_hops: u32,
    /// Idle time before an unparked host's token expires and its claimed mail requeues.
    /// `0` disables idle expiry. Parked `wait_for_messages` calls keep the token alive.
    pub token_idle_timeout_secs: u64,
}

impl Default for RoostConfig {
    fn default() -> Self {
        Self {
            roles_dir: PathBuf::from(".roost/roles"),
            max_hops: DEFAULT_MAX_HOPS,
            token_idle_timeout_secs: DEFAULT_TOKEN_IDLE_TIMEOUT_SECS,
        }
    }
}
