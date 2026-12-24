use std::fmt;

use serde::{Deserialize, Serialize};

use crate::CoreError;

pub const MAX_AGENT_ID_LEN: usize = 64;
pub const MAX_AGENT_FIELD_BYTES: usize = 1024;
pub const MAX_AGENT_INSTRUCTIONS_BYTES: usize = 16_384;

#[derive(Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct AgentId(String);

impl AgentId {
    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        let trimmed = raw.trim();
        let valid = !trimmed.is_empty()
            && trimmed.len() <= MAX_AGENT_ID_LEN
            && trimmed
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
        if !valid {
            return Err(CoreError::InvalidAgentId(raw.to_owned()));
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn as_str(&self) -> &str { &self.0 }
}

impl fmt::Display for AgentId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result { formatter.write_str(&self.0) }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Agent {
    pub id: String,
    pub display_name: String,
    pub role: Option<String>,
    pub instructions: Option<String>,
    pub workspace: String,
    pub profile: Option<String>,
    pub model: Option<String>,
    pub autostart: bool,
    pub zed_thread_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug)]
pub struct NewAgent {
    pub id: String,
    pub display_name: String,
    pub role: Option<String>,
    pub instructions: Option<String>,
    pub workspace: String,
    pub profile: Option<String>,
    pub model: Option<String>,
    pub autostart: bool,
}
