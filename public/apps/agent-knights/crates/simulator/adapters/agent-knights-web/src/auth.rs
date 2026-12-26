use std::{
    collections::HashMap,
    env,
    sync::Arc,
    time::{Duration as StdDuration, Instant},
};

use agent_knights_wire::constant_time_eq;
use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng},
};
use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;
use uuid::Uuid;

use crate::cookies::{ADMIN_SESSION_COOKIE, cookie_value};

const SESSION_TTL_DAYS: i64 = 7;
pub const ADMIN_SESSION_TTL_SECONDS: i64 = SESSION_TTL_DAYS * 24 * 60 * 60;
const MAX_FAILED_LOGINS: u32 = 5;
const FAILURE_WINDOW: StdDuration = StdDuration::from_secs(5 * 60);
const DUMMY_PASSWORD: &str = "agent-knights-dummy-password";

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
    dummy_password_hash: String,
    sessions: Mutex<HashMap<String, DateTime<Utc>>>,
    failures: Mutex<HashMap<String, FailureWindow>>,
}

impl AdminAuth {
    pub fn from_env() -> Self {
        let username = env::var("AGENT_KNIGHTS_ADMIN_USERNAME")
            .ok()
            .filter(|value| !value.trim().is_empty());
        let password_hash = env::var("AGENT_KNIGHTS_ADMIN_PASSWORD_HASH")
            .ok()
            .filter(|value| !value.trim().is_empty());
        let plain_password = env::var("AGENT_KNIGHTS_ADMIN_PASSWORD")
            .ok()
            .filter(|value| !value.is_empty());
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
            eprintln!(
                "warning: AGENT_KNIGHTS_ADMIN_PASSWORD is set; hashing it at startup. Prefer AGENT_KNIGHTS_ADMIN_PASSWORD_HASH for regular use."
            );
            return Self::from_plain_password(username, &plain_password);
        }
        Self::unconfigured()
    }

    pub fn unconfigured() -> Self {
        Self {
            inner: Arc::new(AdminAuthInner {
                account: None,
                dummy_password_hash: dummy_password_hash(""),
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
        let password_hash = password_hash.into();
        let dummy_password_hash = dummy_password_hash(&password_hash);
        Self {
            inner: Arc::new(AdminAuthInner {
                account: Some(AdminAccount {
                    username: username.into(),
                    password_hash,
                }),
                dummy_password_hash,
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
        let username_matches = constant_time_eq(account.username.as_bytes(), username.as_bytes());
        // Always run Argon2, even for a wrong username, so timing does not
        // reveal whether the account exists.
        let parsed_real = PasswordHash::new(&account.password_hash);
        let parsed_dummy = PasswordHash::new(&self.inner.dummy_password_hash);
        let parsed = match (username_matches, parsed_real.as_ref()) {
            (true, Ok(parsed)) => parsed,
            _ => match parsed_dummy.as_ref() {
                Ok(parsed) => parsed,
                Err(_) => return false,
            },
        };
        let verified = Argon2::default().verify_password(password.as_bytes(), parsed).is_ok();
        username_matches && parsed_real.is_ok() && verified
    }

    /// Atomically check the window and reserve one attempt. Concurrent failures
    /// share the same lock and cannot slip past the limit between check and record.
    pub fn begin_login_attempt(&self, key: &str) -> bool {
        let mut failures = self.inner.failures.lock();
        prune_failures(&mut failures);
        let window = failures.entry(key.to_owned()).or_insert_with(|| FailureWindow {
            attempts: 0,
            started_at: Instant::now(),
        });
        if window.attempts >= MAX_FAILED_LOGINS {
            return false;
        }
        window.attempts += 1;
        true
    }

    pub fn complete_login_success(&self, key: &str) {
        let mut failures = self.inner.failures.lock();
        failures.remove(key);
    }

    pub fn create_session(&self) -> String {
        let session_id = Uuid::new_v4().to_string();
        let expires_at = Utc::now() + Duration::days(SESSION_TTL_DAYS);
        let now = Utc::now();
        let mut sessions = self.inner.sessions.lock();
        sessions.retain(|_, expiry| *expiry > now);
        sessions.insert(session_id.clone(), expires_at);
        session_id
    }

    pub fn session_is_valid(&self, session_id: &str) -> bool {
        let now = Utc::now();
        let mut sessions = self.inner.sessions.lock();
        match sessions.get(session_id) {
            Some(expires_at) if *expires_at > now => true,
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
    let salt = SaltString::generate(&mut OsRng);
    Ok(Argon2::default().hash_password(password.as_bytes(), &salt)?.to_string())
}

fn dummy_password_hash(fallback: &str) -> String {
    match hash_password(DUMMY_PASSWORD) {
        Ok(hash) => hash,
        Err(_) => fallback.to_owned(),
    }
}

fn prune_failures(failures: &mut HashMap<String, FailureWindow>) {
    let now = Instant::now();
    failures.retain(|_, window| now.duration_since(window.started_at) < FAILURE_WINDOW);
}

pub fn session_id_from_cookie_header(cookie_header: &str) -> Option<String> {
    cookie_value(cookie_header, ADMIN_SESSION_COOKIE).map(str::to_owned)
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
        assert!(!auth.verify_credentials("adm", "correct horse"));
    }

    #[test]
    fn sessions_validate_and_rate_limit_reserves_attempts_atomically() {
        let auth = AdminAuth::from_plain_password("admin", "secret");
        let session = auth.create_session();
        assert!(auth.session_is_valid(&session));
        auth.destroy_session(&session);
        assert!(!auth.session_is_valid(&session));

        for _ in 0..MAX_FAILED_LOGINS {
            assert!(auth.begin_login_attempt("test"));
        }
        assert!(!auth.begin_login_attempt("test"));
        auth.complete_login_success("test");
        assert!(auth.begin_login_attempt("test"));
        assert!(auth.begin_login_attempt("other-key"));
    }
}
