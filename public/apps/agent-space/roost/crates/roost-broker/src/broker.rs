use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use chrono::{DateTime, Utc};
use roost_core::prelude::*;
use roost_store::prelude::*;
use serde::Serialize;
use tokio::sync::{broadcast, mpsc, mpsc::UnboundedSender};

use crate::BrokerError;

fn is_sender_label_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' || ch == ':'
}

#[derive(Clone, Debug)]
pub struct AssumeRoleResult {
    pub role: String,
    pub token: String,
    pub charter: String,
    pub unread_count: u32,
}

#[derive(Clone, Debug)]
pub struct SendResult {
    pub id: i64,
    pub hop: u32,
    pub needs_human: bool,
}

#[derive(Clone, Debug)]
pub enum WaitOutcome {
    Messages(Vec<Message>),
    Timeout,
    Revoked,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentStatus {
    pub role: String,
    pub online: bool,
    pub gone_for_seconds: Option<u64>,
    pub unread: u32,
    pub in_flight: u32,
    pub needs_human: u32,
}

/// A role that can be assumed: charter files in `roles_dir` plus roles the store
/// has seen. `has_charter` tells whether `roles_dir/<role>.md` exists.
#[derive(Clone, Debug)]
pub struct RoleInfo {
    pub role: String,
    pub has_charter: bool,
    pub online: bool,
    pub unread: u32,
    pub in_flight: u32,
    pub needs_human: u32,
}

#[derive(Clone)]
pub struct RoostBroker {
    store: Arc<SqliteStore>,
    config: Arc<RoostConfig>,
    waiters: Arc<Mutex<HashMap<String, Waiter>>>,
    gone_since: Arc<Mutex<HashMap<String, DateTime<Utc>>>>,
    next_waiter_id: Arc<AtomicU64>,
    events: broadcast::Sender<()>,
}

#[derive(Clone)]
struct Waiter {
    id: u64,
    wake: UnboundedSender<()>,
}

struct WaiterGuard {
    waiters: Arc<Mutex<HashMap<String, Waiter>>>,
    gone_since: Arc<Mutex<HashMap<String, DateTime<Utc>>>>,
    events: broadcast::Sender<()>,
    role: String,
    id: u64,
}

impl Drop for WaiterGuard {
    fn drop(&mut self) {
        let removed = {
            let mut waiters = lock_waiters(&self.waiters);
            if waiters.get(&self.role).map(|waiter| waiter.id) == Some(self.id) {
                waiters.remove(&self.role);
                true
            } else {
                false
            }
        };
        if removed {
            lock_gone(&self.gone_since).insert(self.role.clone(), Utc::now());
            let _ = self.events.send(());
        }
    }
}

fn lock_waiters(waiters: &Mutex<HashMap<String, Waiter>>) -> MutexGuard<'_, HashMap<String, Waiter>> {
    waiters.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_gone(gone_since: &Mutex<HashMap<String, DateTime<Utc>>>) -> MutexGuard<'_, HashMap<String, DateTime<Utc>>> {
    gone_since.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn wait_deadline(timeout_ms: Option<u64>) -> Option<tokio::time::Instant> {
    match timeout_ms {
        Some(milliseconds) if milliseconds > 0 => {
            let clamped = milliseconds.min(MAX_WAIT_TIMEOUT_MS);
            tokio::time::Instant::now().checked_add(Duration::from_millis(clamped))
        }
        Some(_) | None => None,
    }
}

fn default_charter(role: &str) -> String {
    format!(
        "You are acting as the `{role}` role in a multi-agent workspace.\n\n\
         Mail:\n\
         - `wait_for_messages` parks you until mail lands for `{role}`. It returns a batch.\n\
         - Handle every message in the batch, `ack` it, and reply with `send_message` when needed.\n\
         - Then call `wait_for_messages` again with the same token. Never end your turn unless the human tells you to stop.\n\
         - If `wait_for_messages` returns a timeout, call it again immediately.\n\
         - If the human asks you to assume a role, call `list_roles` first and confirm the exact name; ask the human rather than assuming a typo.\n\n\
         Never paste your token into message subjects or bodies."
    )
}

fn token_heartbeat_interval(idle_timeout_secs: u64) -> Duration {
    Duration::from_millis((idle_timeout_secs.saturating_mul(1000) / 4).max(100))
}

impl RoostBroker {
    pub fn new(store: SqliteStore, config: RoostConfig) -> Self {
        Self::with_shared_store(Arc::new(store), config)
    }

    pub fn with_shared_store(store: Arc<SqliteStore>, config: RoostConfig) -> Self {
        Self {
            store,
            config: Arc::new(config),
            waiters: Arc::new(Mutex::new(HashMap::new())),
            gone_since: Arc::new(Mutex::new(HashMap::new())),
            next_waiter_id: Arc::new(AtomicU64::new(1)),
            events: broadcast::channel(64).0,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<()> {
        self.events.subscribe()
    }

    fn emit(&self) {
        let _ = self.events.send(());
    }

    pub fn assume_role(&self, role: &str) -> Result<AssumeRoleResult, BrokerError> {
        self.expire_stale_tokens()?;
        let role = RoleName::parse(role)?;
        let token = new_token();
        let hash = token_hash(&token);

        self.store.assume_role(role.as_str(), &hash, &now())?;
        if let Some(waiter) = self.remove_waiter(role.as_str()) {
            let _ = waiter.wake.send(());
        }

        let charter = self.load_charter(role.as_str());
        let unread_count = self.store.unread_count(role.as_str())?;
        self.emit();
        Ok(AssumeRoleResult {
            role: role.as_str().to_owned(),
            token,
            charter,
            unread_count,
        })
    }

    pub async fn wait_for_messages(&self, token: &str, timeout_ms: Option<u64>) -> Result<WaitOutcome, BrokerError> {
        self.expire_stale_tokens()?;
        let hash = token_hash(normalize_token(token));
        let status = self.store.token_status(&hash)?.ok_or(BrokerError::InvalidToken)?;
        if status.revoked {
            return Ok(WaitOutcome::Revoked);
        }
        let role = status.role;
        self.store.touch_token(&hash, &now())?;

        let waiter_id = self.next_waiter_id.fetch_add(1, Ordering::Relaxed);
        let (wake, mut wake_rx) = mpsc::unbounded_channel();
        // Register before checking unread: a send that lands after this point
        // either wakes us or is claimed on the next loop, so there's no lost-wake window.
        {
            let mut waiters = lock_waiters(&self.waiters);
            if waiters.contains_key(&role) {
                return Err(BrokerError::RoleAlreadyParked(role));
            }
            waiters.insert(role.clone(), Waiter { id: waiter_id, wake });
        }
        self.mark_role_online(&role);
        self.emit();
        let _guard = WaiterGuard {
            waiters: self.waiters.clone(),
            gone_since: self.gone_since.clone(),
            events: self.events.clone(),
            role: role.clone(),
            id: waiter_id,
        };
        // Re-check after registering: a takeover that landed between the first
        // status read and this insert would otherwise leave a stale waiter that
        // blocks the new host until this loop notices the revocation.
        if self.store.token_status(&hash)?.is_some_and(|status| status.revoked) {
            return Ok(WaitOutcome::Revoked);
        }

        let deadline = wait_deadline(timeout_ms);
        let mut heartbeat = (self.config.token_idle_timeout_secs > 0).then(|| {
            let mut interval = tokio::time::interval(token_heartbeat_interval(self.config.token_idle_timeout_secs));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            interval
        });
        if let Some(interval) = heartbeat.as_mut() {
            // Consume the immediate first tick; we just touched the token above.
            interval.tick().await;
        }

        loop {
            match self.store.claim_unread(&role, &hash, &now())? {
                ClaimOutcome::Messages(messages) => {
                    self.store.touch_token(&hash, &now())?;
                    self.emit();
                    return Ok(WaitOutcome::Messages(messages));
                }
                ClaimOutcome::Revoked => return Ok(WaitOutcome::Revoked),
                ClaimOutcome::InvalidToken => return Err(BrokerError::InvalidToken),
                ClaimOutcome::Empty => {}
            }

            let woken = match deadline {
                None => {
                    if let Some(interval) = heartbeat.as_mut() {
                        tokio::select! {
                            woken = wake_rx.recv() => woken,
                            _ = interval.tick() => {
                                self.store.touch_token(&hash, &now())?;
                                continue;
                            }
                        }
                    } else {
                        wake_rx.recv().await
                    }
                }
                Some(deadline) => {
                    if let Some(interval) = heartbeat.as_mut() {
                        tokio::select! {
                            woken = wake_rx.recv() => woken,
                            _ = tokio::time::sleep_until(deadline) => return Ok(WaitOutcome::Timeout),
                            _ = interval.tick() => {
                                self.store.touch_token(&hash, &now())?;
                                continue;
                            }
                        }
                    } else {
                        match tokio::time::timeout_at(deadline, wake_rx.recv()).await {
                            Ok(woken) => woken,
                            Err(_) => return Ok(WaitOutcome::Timeout),
                        }
                    }
                }
            };
            if woken.is_none() {
                return Ok(WaitOutcome::Revoked);
            }
        }
    }

    pub fn send_message(
        &self,
        token: &str,
        to: &str,
        subject: &str,
        body: &str,
        reply_to: Option<i64>,
    ) -> Result<SendResult, BrokerError> {
        let (from, hash) = self.authenticate(token)?;
        self.deliver_mail(Some(&hash), from.as_str(), to, subject, body, reply_to)
    }

    /// Human/producer entry point (dashboard, `control-tower notify`, scripts):
    /// no role token, but the label can't impersonate an existing role.
    pub fn send_from_system(
        &self,
        from: &str,
        to: &str,
        subject: &str,
        body: &str,
        reply_to: Option<i64>,
    ) -> Result<SendResult, BrokerError> {
        let from = from.trim();
        let valid_label = !from.is_empty() && from.len() <= MAX_ROLE_NAME_LEN && from.chars().all(is_sender_label_char);
        if !valid_label {
            return Err(BrokerError::InvalidSender(from.to_owned()));
        }
        if self.store.roles()?.iter().any(|role| role == from) {
            return Err(BrokerError::InvalidSender(from.to_owned()));
        }
        self.deliver_mail(None, from, to, subject, body, reply_to)
    }

    fn deliver_mail(
        &self,
        token_hash: Option<&[u8; 32]>,
        from: &str,
        to: &str,
        subject: &str,
        body: &str,
        reply_to: Option<i64>,
    ) -> Result<SendResult, BrokerError> {
        let subject = subject.trim();
        let to_role = if to.trim() == "*" {
            "*".to_owned()
        } else {
            RoleName::parse(to)?.as_str().to_owned()
        };
        if subject.len() > MAX_SUBJECT_BYTES {
            return Err(BrokerError::MessageTooLong {
                field: "subject",
                bytes: subject.len(),
                max: MAX_SUBJECT_BYTES,
            });
        }
        if body.len() > MAX_BODY_BYTES {
            return Err(BrokerError::MessageTooLong {
                field: "body",
                bytes: body.len(),
                max: MAX_BODY_BYTES,
            });
        }
        if contains_token_like(subject) || contains_token_like(body) {
            return Err(BrokerError::TokenLeak);
        }

        let hop = match reply_to {
            Some(parent_id) => match self.store.message_hop_for_role(parent_id, from)? {
                Some(parent_hop) => parent_hop.saturating_add(1),
                None => return Err(BrokerError::ReplyTargetNotFound(parent_id)),
            },
            None => 0,
        };
        let needs_human = hop > self.config.max_hops;
        let mode = if needs_human {
            DeliveryMode::NeedsHuman
        } else {
            DeliveryMode::Waking
        };
        let sent = self
            .store
            .insert_message(
                NewMessage {
                    token_hash,
                    from_role: from,
                    to_role: &to_role,
                    subject,
                    body,
                    reply_to,
                    hop,
                    mode,
                },
                &now(),
            )?
            .ok_or_else(|| BrokerError::TokenRevoked(from.to_owned()))?;

        if !needs_human {
            for recipient in &sent.recipients {
                self.wake_role(recipient);
            }
        }
        self.emit();
        Ok(SendResult {
            id: sent.id,
            hop,
            needs_human,
        })
    }

    pub fn ack(&self, token: &str, ids: &[i64]) -> Result<u32, BrokerError> {
        let (role, hash) = self.authenticate(token)?;
        let acked = self.store.ack(role.as_str(), &hash, ids, &now())?;
        self.emit();
        Ok(acked)
    }

    pub fn recent_entries(&self, limit: Option<u32>) -> Result<Vec<MailboxEntry>, BrokerError> {
        let limit = limit.unwrap_or(DEFAULT_READ_LIMIT).clamp(1, MAX_READ_LIMIT);
        Ok(self.store.recent_entries(limit)?)
    }

    pub fn read_messages(
        &self,
        token: &str,
        since_id: Option<i64>,
        limit: Option<u32>,
        query: Option<&str>,
    ) -> Result<Vec<MailboxEntry>, BrokerError> {
        let (role, _) = self.authenticate(token)?;
        let limit = limit.unwrap_or(DEFAULT_READ_LIMIT).clamp(1, MAX_READ_LIMIT);
        Ok(self.store.read_messages(role.as_str(), since_id, limit, query)?)
    }

    pub fn release_role(&self, token: &str) -> Result<(), BrokerError> {
        self.expire_stale_tokens()?;
        let hash = token_hash(normalize_token(token));
        match self.store.token_status(&hash)? {
            None => return Err(BrokerError::InvalidToken),
            Some(status) => {
                if status.revoked {
                    return Err(BrokerError::TokenRevoked(status.role));
                }
            }
        }

        let role = self.store.revoke_token(&hash, &now())?.ok_or(BrokerError::InvalidToken)?;
        if let Some(waiter) = self.remove_waiter(&role) {
            let _ = waiter.wake.send(());
        }
        self.emit();
        Ok(())
    }

    pub fn requeue_held(&self, role: &str) -> Result<u32, BrokerError> {
        let role = RoleName::parse(role)?;
        let requeued = self.store.requeue_needs_human(role.as_str())?;
        if requeued > 0 {
            self.wake_role(role.as_str());
            self.emit();
        }
        Ok(requeued)
    }

    pub fn list_agents(&self) -> Result<Vec<AgentStatus>, BrokerError> {
        self.expire_stale_tokens()?;
        let online: HashSet<String> = lock_waiters(&self.waiters).keys().cloned().collect();
        let gone_since = lock_gone(&self.gone_since).clone();
        let now = Utc::now();
        let roles = self.store.roles()?;
        roles
            .into_iter()
            .map(|role| {
                let counts = self.store.delivery_counts(&role)?;
                let is_online = online.contains(&role);
                let gone_for_seconds = if is_online {
                    None
                } else {
                    Some(self.gone_for_seconds(&role, &gone_since, now)?)
                };
                Ok(AgentStatus {
                    online: is_online,
                    gone_for_seconds,
                    role,
                    unread: counts.unread,
                    in_flight: counts.claimed,
                    needs_human: counts.needs_human,
                })
            })
            .collect()
    }

    fn gone_for_seconds(
        &self,
        role: &str,
        gone_since: &HashMap<String, DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Result<u64, BrokerError> {
        let since = match gone_since.get(role) {
            Some(since) => *since,
            None => match self.store.role_last_seen_at(role)? {
                Some(text) => DateTime::parse_from_rfc3339(&text)
                    .map(|stamp| stamp.with_timezone(&Utc))
                    .unwrap_or(now),
                None => now,
            },
        };
        Ok(u64::try_from(now.signed_duration_since(since).num_seconds()).unwrap_or(0))
    }

    /// Roles available to assume: charter files in `roles_dir` plus roles the
    /// store already knows. Call before `assume_role` to catch human typos.
    pub fn list_roles(&self) -> Result<Vec<RoleInfo>, BrokerError> {
        self.expire_stale_tokens()?;
        let online: HashSet<String> = lock_waiters(&self.waiters).keys().cloned().collect();
        let mut names: BTreeSet<String> = self.store.roles()?.into_iter().collect();
        if let Ok(entries) = std::fs::read_dir(&self.config.roles_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|extension| extension.to_str()) != Some("md") {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                    continue;
                };
                if let Ok(role) = RoleName::parse(stem) {
                    names.insert(role.as_str().to_owned());
                }
            }
        }
        names
            .into_iter()
            .map(|role| {
                let counts = self.store.delivery_counts(&role)?;
                Ok(RoleInfo {
                    has_charter: self.charter_exists(&role),
                    online: online.contains(&role),
                    unread: counts.unread,
                    in_flight: counts.claimed,
                    needs_human: counts.needs_human,
                    role,
                })
            })
            .collect()
    }

    fn expire_stale_tokens(&self) -> Result<u32, BrokerError> {
        let ttl = self.config.token_idle_timeout_secs;
        if ttl == 0 {
            return Ok(0);
        }
        let now_dt = Utc::now();
        let now_text = now_dt.to_rfc3339();
        let seconds = i64::try_from(ttl.min(3_155_760_000)).unwrap_or(3_155_760_000);
        let cutoff = (now_dt - chrono::Duration::seconds(seconds)).to_rfc3339();
        let expired = self.store.expire_stale_tokens(&cutoff, &now_text)?;
        for role in &expired {
            if let Some(waiter) = self.remove_waiter(role) {
                let _ = waiter.wake.send(());
            }
        }
        if !expired.is_empty() {
            self.emit();
        }
        Ok(u32::try_from(expired.len()).unwrap_or(0))
    }

    fn authenticate(&self, token: &str) -> Result<(RoleName, [u8; 32]), BrokerError> {
        self.expire_stale_tokens()?;
        let hash = token_hash(normalize_token(token));
        match self.store.token_status(&hash)? {
            None => Err(BrokerError::InvalidToken),
            Some(status) => {
                if status.revoked {
                    return Err(BrokerError::TokenRevoked(status.role));
                }
                self.store.touch_token(&hash, &now())?;
                Ok((RoleName::parse(&status.role)?, hash))
            }
        }
    }

    fn load_charter(&self, role: &str) -> String {
        let path = self.config.roles_dir.join(format!("{role}.md"));
        std::fs::read_to_string(path).unwrap_or_else(|_| default_charter(role))
    }

    fn charter_exists(&self, role: &str) -> bool {
        self.config.roles_dir.join(format!("{role}.md")).is_file()
    }

    fn mark_role_online(&self, role: &str) {
        lock_gone(&self.gone_since).remove(role);
    }

    fn remove_waiter(&self, role: &str) -> Option<Waiter> {
        let waiter = lock_waiters(&self.waiters).remove(role);
        if waiter.is_some() {
            lock_gone(&self.gone_since).insert(role.to_owned(), Utc::now());
        }
        waiter
    }

    fn wake_role(&self, role: &str) {
        let waiter = lock_waiters(&self.waiters).get(role).cloned();
        if let Some(waiter) = waiter {
            let _ = waiter.wake.send(());
        }
    }
}
