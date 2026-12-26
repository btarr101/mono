use std::env;

pub const ADMIN_SESSION_COOKIE: &str = "ak_admin_session";
pub const VIEWER_TOKEN_COOKIE: &str = "ak_token";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SameSitePolicy {
    Lax,
    Strict,
    None,
}

impl SameSitePolicy {
    fn label(self) -> &'static str {
        match self {
            SameSitePolicy::Lax => "Lax",
            SameSitePolicy::Strict => "Strict",
            SameSitePolicy::None => "None",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "lax" => Some(SameSitePolicy::Lax),
            "strict" => Some(SameSitePolicy::Strict),
            "none" => Some(SameSitePolicy::None),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CookieConfig {
    pub secure: bool,
    pub same_site: SameSitePolicy,
}

impl Default for CookieConfig {
    /// Safe default: `Secure` + `SameSite=Lax`. Plain-HTTP local dev can opt
    /// out with `AGENT_KNIGHTS_WEB_COOKIE_SECURE=false`.
    fn default() -> Self {
        Self {
            secure: true,
            same_site: SameSitePolicy::Lax,
        }
    }
}

impl CookieConfig {
    pub fn from_env() -> Self {
        let mut config = Self::default();
        if let Ok(raw) = env::var("AGENT_KNIGHTS_WEB_COOKIE_SECURE") {
            match parse_bool(&raw) {
                Some(secure) => config.secure = secure,
                None => eprintln!("warning: ignoring invalid AGENT_KNIGHTS_WEB_COOKIE_SECURE={raw:?} (expected true/false)"),
            }
        }
        if let Ok(raw) = env::var("AGENT_KNIGHTS_WEB_COOKIE_SAME_SITE") {
            match SameSitePolicy::parse(&raw) {
                Some(same_site) => config.same_site = same_site,
                None => {
                    eprintln!("warning: ignoring invalid AGENT_KNIGHTS_WEB_COOKIE_SAME_SITE={raw:?} (expected lax/strict/none)")
                }
            }
        }
        config
    }

    pub fn set_cookie_header(&self, name: &str, value: &str, max_age_seconds: i64) -> String {
        let secure = if self.secure { "; Secure" } else { "" };
        format!(
            "{name}={value}; Path=/; HttpOnly; SameSite={}; Max-Age={max_age_seconds}{secure}",
            self.same_site.label()
        )
    }

    pub fn clear_cookie_header(&self, name: &str) -> String { self.set_cookie_header(name, "", 0) }
}

/// Single-pass cookie lookup with no per-cookie allocation.
pub fn cookie_value<'a>(cookie_header: &'a str, name: &str) -> Option<&'a str> {
    cookie_header.split(';').find_map(|part| {
        let (key, value) = part.split_once('=')?;
        if key.trim() != name {
            return None;
        }
        let value = value.trim();
        (!value.is_empty()).then_some(value)
    })
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_lookup_does_not_match_prefixes_or_empty_values() {
        let header = "ak_token=abc; ak_admin_session=; xak_token=no";
        assert_eq!(cookie_value(header, "ak_token"), Some("abc"));
        assert_eq!(cookie_value(header, "ak_admin_session"), None);
        assert_eq!(cookie_value("ak_tokenizer=bad", "ak_token"), None);
        assert_eq!(cookie_value("ak_token = a b ", "ak_token"), Some("a b"));
    }

    #[test]
    fn cookie_headers_include_configured_flags() {
        let secure = CookieConfig {
            secure: true,
            same_site: SameSitePolicy::Strict,
        };
        let header = secure.set_cookie_header("ak_token", "v", 60);
        assert!(header.contains("HttpOnly"), "{header}");
        assert!(header.contains("SameSite=Strict"), "{header}");
        assert!(header.contains("; Secure"), "{header}");

        let local = CookieConfig {
            secure: false,
            same_site: SameSitePolicy::Lax,
        };
        let header = local.set_cookie_header("ak_token", "v", 60);
        assert!(!header.contains("Secure"), "{header}");
        assert!(header.contains("SameSite=Lax"), "{header}");
        assert!(local.clear_cookie_header("ak_token").contains("Max-Age=0"));
    }
}
