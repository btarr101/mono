use std::fmt;

use crate::CoreError;

pub const MAX_ROLE_NAME_LEN: usize = 64;

#[derive(Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct RoleName(String);

impl RoleName {
    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        let trimmed = raw.trim();
        let valid = !trimmed.is_empty()
            && trimmed.len() <= MAX_ROLE_NAME_LEN
            && trimmed
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
        if !valid {
            return Err(CoreError::InvalidRoleName(raw.to_owned()));
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RoleName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_names_reject_paths_and_broadcast() {
        assert!(RoleName::parse("dev-agent").is_ok());
        assert!(RoleName::parse("dev_2").is_ok());
        assert!(RoleName::parse("../escape").is_err());
        assert!(RoleName::parse("*").is_err());
        assert!(RoleName::parse("").is_err());
    }
}
