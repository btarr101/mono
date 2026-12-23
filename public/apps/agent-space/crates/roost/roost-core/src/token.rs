use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const TOKEN_PREFIX: &str = "rk1.";

pub fn new_token() -> String {
    format!("{TOKEN_PREFIX}{}", Uuid::new_v4().simple())
}

pub fn normalize_token(raw: &str) -> &str {
    raw.trim().trim_matches(['"', '\'']).trim()
}

pub fn token_hash(token: &str) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(token.as_bytes());
    digest.finalize().into()
}

/// Messages and notes are visible to other agents, so a pasted token would leak
/// the sender's identity. Reject anything that looks like one instead of storing it.
pub fn contains_token_like(text: &str) -> bool {
    let lowercase = text.to_ascii_lowercase();
    for (start, _) in lowercase.match_indices(TOKEN_PREFIX) {
        let rest = &text[start + TOKEN_PREFIX.len()..];
        let len = rest
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
            .count();
        if len >= 8 {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_pasted_tokens() {
        let token = new_token();
        assert!(contains_token_like(&format!("use {token}")));
        assert!(contains_token_like("USE RK1.ABCDEFGH1234"));
        assert!(!contains_token_like("rk1. is just a prefix"));
    }
}
