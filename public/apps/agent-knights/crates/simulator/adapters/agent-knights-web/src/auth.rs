use std::{
    collections::HashMap,
    env,
    sync::Arc,
    time::{Duration as StdDuration, Instant},
};

use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
};
use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;
use uuid::Uuid;

pub const ADMIN_SESSION_COOKIE: &str = "ak_admin_session";
const SESSION_TTL_DAYS: i64 = 7;
const MAX_FAILED_LOGINS: u32 = 5;
const FAILURE_WINDOW: StdDuration = StdDuration::from_secs(5 * 60);

struct AdminAccount {
    username: String,
    password_hash: String,
}

struct FailureWindow {
    attempts: u32,
    started_at: Instant,
}

#[derive(Clone)]
pub struct AdminAuth {
    inner: Arc<AdminAuthInner>,
}

struct AdminAuthInner {
    account: Option<AdminAccount>,
    sessions: Mutex<HashMap<String, DateTime<Utc>>>,
    failures: Mutex<HashMap<String, FailureWindow>>,
}

impl AdminAuth {
    pub fn from_env() -> Self {
        let username = env::var("AK_ADMIN_USERNAME").ok().filter(|value| !value.trim().is_empty());
        let password_hash = env::var("AK_ADMIN_PASSWORD_HASH")
            .ok()
            .filter(|value| !value.trim().is_empty());
        let plain_password = env::var("AK_ADMIN_PASSWORD").ok().filter(|value| !value.is_empty());
        Self::from_sources(username, password_hash, plain_password)
    }

    fn from_sources(username: Option<String>, password_hash: Option<String>, plain_password: Option<String>) -> Self {
        let Some(username) = username else {
            return Self::unconfigured();
        };
        if let Some(password_hash) = password_hash {
            return Self::with_password_hash(username, password_hash);
        }
        if let Some(plain_password) = plain_password {
            eprintln!("warning: AK_ADMIN_PASSWORD is set; hashing it at startup. Prefer AK_ADMIN_PASSWORD_HASH for regular use.");
            return Self::from_plain_password(username, &plain_password);
        }
        Self::unconfigured()
    }

    pub fn unconfigured() -> Self {
        Self {
            inner: Arc::new(AdminAuthInner {
                account: None,
                sessions: Mutex::new(HashMap::new()),
                failures: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn from_plain_password(username: impl Into<String>, password: &str) -> Self {
        match hash_password(password) {
            Ok(password_hash) => Self::with_password_hash(username, password_hash),
            Err(error) => {
                eprintln!("warning: failed to hash admin password: {error}");
                Self::unconfigured()
            }
        }
    }

    pub fn with_password_hash(username: impl Into<String>, password_hash: impl Into<String>) -> Self {
        Self {
            inner: Arc::new(AdminAuthInner {
                account: Some(AdminAccount {
                    username: username.into(),
                    password_hash: password_hash.into(),
                }),
                sessions: Mutex::new(HashMap::new()),
                failures: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn is_configured(&self) -> bool { self.inner.account.is_some() }

    pub fn username(&self) -> Option<&str> { self.inner.account.as_ref().map(|account| account.username.as_str()) }

    pub fn verify_credentials(&self, username: &str, password: &str) -> bool {
        let Some(account) = &self.inner.account else {
            return false;
        };
        if account.username != username {
            return false;
        }
        let Ok(parsed) = PasswordHash::new(&account.password_hash) else {
            return false;
        };
        Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok()
    }

    pub fn allow_login_attempt(&self, key: &str) -> bool {
        let mut failures = self.inner.failures.lock();
        prune_failures(&mut failures, key);
        failures.get(key).is_none_or(|window| window.attempts < MAX_FAILED_LOGINS)
    }

    pub fn record_login_failure(&self, key: &str) {
        let mut failures = self.inner.failures.lock();
        prune_failures(&mut failures, key);
        let window = failures.entry(key.to_owned()).or_insert_with(|| FailureWindow {
            attempts: 0,
            started_at: Instant::now(),
        });
        window.attempts += 1;
    }

    pub fn clear_login_failures(&self, key: &str) { self.inner.failures.lock().remove(key); }

    pub fn create_session(&self) -> String {
        let session_id = Uuid::new_v4().to_string();
        let expires_at = Utc::now() + Duration::days(SESSION_TTL_DAYS);
        let mut sessions = self.inner.sessions.lock();
        sessions.retain(|_, expiry| *expiry > Utc::now());
        sessions.insert(session_id.clone(), expires_at);
        session_id
    }

    pub fn session_is_valid(&self, session_id: &str) -> bool {
        let mut sessions = self.inner.sessions.lock();
        match sessions.get(session_id) {
            Some(expires_at) if *expires_at > Utc::now() => true,
            Some(_) => {
                sessions.remove(session_id);
                false
            }
            None => false,
        }
    }

    pub fn destroy_session(&self, session_id: &str) { self.inner.sessions.lock().remove(session_id); }
}

pub fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let salt = SaltString::encode_b64(Uuid::new_v4().as_bytes())?;
    Ok(Argon2::default().hash_password(password.as_bytes(), &salt)?.to_string())
}

pub fn session_cookie_header(session_id: &str) -> String {
    format!(
        "{ADMIN_SESSION_COOKIE}={session_id}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        SESSION_TTL_DAYS * 24 * 60 * 60
    )
}

pub fn clear_session_cookie_header() -> String { format!("{ADMIN_SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0") }

pub fn session_id_from_cookie_header(cookie_header: &str) -> Option<String> {
    for part in cookie_header.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix(&format!("{ADMIN_SESSION_COOKIE}=")) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn prune_failures(failures: &mut HashMap<String, FailureWindow>, key: &str) {
    if failures
        .get(key)
        .is_some_and(|window| window.started_at.elapsed() >= FAILURE_WINDOW)
    {
        failures.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashed_password_verifies_and_rejects_wrong_password() {
        let hash = hash_password("correct horse").unwrap();
        let auth = AdminAuth::with_password_hash("admin", hash);
        assert!(auth.verify_credentials("admin", "correct horse"));
        assert!(!auth.verify_credentials("admin", "wrong"));
        assert!(!auth.verify_credentials("someone", "correct horse"));
    }

    #[test]
    fn sessions_validate_and_rate_limit_counts_failures() {
        let auth = AdminAuth::from_plain_password("admin", "secret");
        let session = auth.create_session();
        assert!(auth.session_is_valid(&session));
        auth.destroy_session(&session);
        assert!(!auth.session_is_valid(&session));

        assert!(auth.allow_login_attempt("test"));
        for _ in 0..MAX_FAILED_LOGINS {
            auth.record_login_failure("test");
        }
        assert!(!auth.allow_login_attempt("test"));
        auth.clear_login_failures("test");
        assert!(auth.allow_login_attempt("test"));
    }
}
