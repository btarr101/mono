use std::fmt::Display;

use agent_knights_core::CoreError;

pub fn storage_error(context: &str, error: impl Display) -> CoreError { CoreError::Storage(format!("{context}: {error}")) }
