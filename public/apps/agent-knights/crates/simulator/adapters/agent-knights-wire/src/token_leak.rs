use std::fmt::{self, Display, Formatter};

pub use agent_knights_core::SEAT_HANDLE_PREFIXES;

pub const JWT_HEADER_PREFIX: &str = "eyJ";
const TOKEN_LEAK_MESSAGE: &str = "tokens may not appear in thoughts or messages (including compact ak1./ak2. seat handles)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenLeakError;

impl Display for TokenLeakError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result { formatter.write_str(TOKEN_LEAK_MESSAGE) }
}

impl std::error::Error for TokenLeakError {}

/// Reject known bound credentials or token-shaped strings in user-authored
/// thoughts/messages.
pub fn ensure_no_token_leak(text: &str, extra_tokens: &[&str]) -> Result<(), TokenLeakError> {
    if contains_token_leak(text, extra_tokens) {
        Err(TokenLeakError)
    } else {
        Ok(())
    }
}

pub fn contains_token_leak(text: &str, extra_tokens: &[&str]) -> bool {
    extra_tokens.iter().any(|token| !token.is_empty() && text.contains(*token))
        || contains_jwt_like(text)
        || contains_seat_handle_like(text)
}

fn is_base64url(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn contains_jwt_like(text: &str) -> bool {
    for (start, _) in text.match_indices(JWT_HEADER_PREFIX) {
        let rest = &text[start..];
        let Some(first_dot) = rest.find('.') else {
            continue;
        };
        if first_dot < 8 || !is_base64url(&rest[..first_dot]) {
            continue;
        }
        let after_first = &rest[first_dot + 1..];
        let Some(second_dot) = after_first.find('.') else {
            continue;
        };
        if second_dot < 8 || !is_base64url(&after_first[..second_dot]) {
            continue;
        }
        let signature = &after_first[second_dot + 1..];
        let signature_len = signature
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-' || *byte == b'_')
            .count();
        if signature_len >= 8 {
            return true;
        }
    }
    false
}

fn contains_seat_handle_like(text: &str) -> bool {
    for prefix in SEAT_HANDLE_PREFIXES {
        for (start, _) in text.match_indices(prefix) {
            let rest = &text[start..];
            let candidate = rest
                .bytes()
                .take_while(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'.')
                .count();
            if candidate >= 8 && rest[..candidate].matches('.').count() >= 3 {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_tokens_and_handles_are_rejected() {
        let bound = "ak1.game.seat.deadbeef";
        assert!(ensure_no_token_leak(&format!("paste {bound}"), &[bound]).is_err());
        assert!(ensure_no_token_leak("a raw seat handle ak1.abcd.efgh.1234", &[]).is_err());
        assert!(ensure_no_token_leak("a raw seat handle ak2.abcd.efgh.1234", &[]).is_err());
        assert!(ensure_no_token_leak("not a handle ak1.ab", &[]).is_ok());
    }

    #[test]
    fn jwt_like_strings_are_rejected_but_normal_prose_is_not() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJnYW1lX2lkIjoieCJ9.c2lnbmF0dXJlMTIz";
        assert!(ensure_no_token_leak(&format!("here is {jwt}"), &[]).is_err());
        assert!(ensure_no_token_leak("The whale is eyJ but not a token", &[]).is_ok());
        assert!(ensure_no_token_leak("play land, attack with Isamaru", &[]).is_ok());
    }

    #[test]
    fn empty_extra_tokens_do_not_match_everything() {
        assert!(ensure_no_token_leak("normal text", &[""]).is_ok());
    }
}
