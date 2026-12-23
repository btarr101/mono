use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use fs2::FileExt;
use roost_core::prelude::*;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::StoreError;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS roles (
    name TEXT PRIMARY KEY NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS tokens (
    token_hash BLOB PRIMARY KEY NOT NULL,
    role TEXT NOT NULL,
    issued_at TEXT NOT NULL,
    last_seen_at TEXT,
    revoked_at TEXT
);

CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    from_role TEXT NOT NULL,
    to_role TEXT NOT NULL,
    subject TEXT NOT NULL,
    body TEXT NOT NULL,
    reply_to INTEGER,
    hop INTEGER NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS deliveries (
    message_id INTEGER NOT NULL REFERENCES messages(id),
    recipient_role TEXT NOT NULL,
    state TEXT NOT NULL,
    claimed_by BLOB,
    claimed_at TEXT,
    acked_at TEXT,
    PRIMARY KEY (message_id, recipient_role)
);
";

pub struct SqliteStore {
    conn: Mutex<Connection>,
    _lock: Option<File>,
}

#[derive(Clone, Debug)]
pub struct TokenStatus {
    pub role: String,
    pub revoked: bool,
}

#[derive(Clone, Debug)]
pub struct SentMessage {
    pub id: i64,
    pub recipients: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DeliveryCounts {
    pub unread: u32,
    pub claimed: u32,
    pub needs_human: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeliveryMode {
    Waking,
    NeedsHuman,
}

#[derive(Clone, Copy, Debug)]
pub struct NewMessage<'a> {
    pub token_hash: Option<&'a [u8; 32]>,
    pub from_role: &'a str,
    pub to_role: &'a str,
    pub subject: &'a str,
    pub body: &'a str,
    pub reply_to: Option<i64>,
    pub hop: u32,
    pub mode: DeliveryMode,
}

#[derive(Clone, Debug)]
pub enum ClaimOutcome {
    Messages(Vec<Message>),
    Empty,
    Revoked,
    InvalidToken,
}

fn lock_path_for(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|name| name.to_os_string()).unwrap_or_default();
    name.push(".lock");
    path.with_file_name(name)
}

fn row_to_message(row: &Row<'_>) -> rusqlite::Result<Message> {
    Ok(Message {
        id: row.get(0)?,
        from: row.get(1)?,
        to: row.get(2)?,
        subject: row.get(3)?,
        body: row.get(4)?,
        reply_to: row.get(5)?,
        hop: u32::try_from(row.get::<_, i64>(6)?).unwrap_or(0),
        created_at: row.get(7)?,
    })
}

fn entries_from_raw(raw_rows: Vec<(Message, String, String)>) -> Result<Vec<MailboxEntry>, StoreError> {
    raw_rows
        .into_iter()
        .map(|(message, recipient, state)| {
            let state = DeliveryState::parse(&state).ok_or(StoreError::InvalidDeliveryState(state))?;
            Ok(MailboxEntry {
                message,
                recipient,
                state,
            })
        })
        .collect()
}

impl SqliteStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        let lock_path = lock_path_for(path);
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)?;
        lock.try_lock_exclusive()
            .map_err(|_| StoreError::StoreInUse(lock_path.display().to_string()))?;
        Self::init(Connection::open(path)?, Some(lock))
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::init(Connection::open_in_memory()?, None)
    }

    fn init(conn: Connection, lock: Option<File>) -> Result<Self, StoreError> {
        conn.busy_timeout(Duration::from_millis(5000))?;
        // journal_mode returns a row ("wal" or "memory"), so query_row rather than execute_batch.
        let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(SCHEMA)?;
        // Migration for stores created before token idle expiry landed.
        let has_last_seen = {
            let mut statement = conn.prepare("PRAGMA table_info(tokens)")?;
            let names = statement
                .query_map([], |row| row.get::<_, String>(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            names.iter().any(|name| name == "last_seen_at")
        };
        if !has_last_seen {
            conn.execute_batch("ALTER TABLE tokens ADD COLUMN last_seen_at TEXT")?;
        }
        Ok(Self {
            conn: Mutex::new(conn),
            _lock: lock,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Claims a role for a fresh token: the previous active token is revoked and
    /// any mail it had claimed but not acked goes back to unread so the new host
    /// doesn't lose work the old thread never finished.
    pub fn assume_role(&self, role: &str, token_hash: &[u8; 32], now: &str) -> Result<(), StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;

        let previous_tokens: Vec<Vec<u8>> = {
            let mut statement = tx.prepare("SELECT token_hash FROM tokens WHERE role = ?1 AND revoked_at IS NULL")?;
            let rows = statement.query_map(params![role], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for previous in &previous_tokens {
            tx.execute(
                "UPDATE tokens SET revoked_at = ?1 WHERE token_hash = ?2",
                params![now, previous],
            )?;
            tx.execute(
                "UPDATE deliveries SET state = 'unread', claimed_by = NULL, claimed_at = NULL WHERE claimed_by = ?1 AND state = 'claimed'",
                params![previous],
            )?;
        }

        tx.execute(
            "INSERT INTO tokens (token_hash, role, issued_at, last_seen_at) VALUES (?1, ?2, ?3, ?3)",
            params![&token_hash[..], role, now],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO roles (name, created_at) VALUES (?1, ?2)",
            params![role, now],
        )?;

        tx.commit()?;
        Ok(())
    }

    pub fn token_status(&self, token_hash: &[u8; 32]) -> Result<Option<TokenStatus>, StoreError> {
        let conn = self.lock();
        let status = conn
            .query_row(
                "SELECT role, revoked_at IS NOT NULL FROM tokens WHERE token_hash = ?1",
                params![&token_hash[..]],
                |row| {
                    let role: String = row.get(0)?;
                    let revoked: i64 = row.get(1)?;
                    Ok(TokenStatus {
                        role,
                        revoked: revoked != 0,
                    })
                },
            )
            .optional()?;
        Ok(status)
    }

    /// Most recent activity across the role's tokens; lets the dashboard age its
    /// "gone for" timer when the broker has no in-memory drop time (fresh start).
    pub fn role_last_seen_at(&self, role: &str) -> Result<Option<String>, StoreError> {
        let conn = self.lock();
        let last_seen = conn.query_row(
            "SELECT MAX(COALESCE(last_seen_at, issued_at)) FROM tokens WHERE role = ?1",
            params![role],
            |row| row.get(0),
        )?;
        Ok(last_seen)
    }

    /// Records host activity so idle-token expiry doesn't revoke a live token.
    pub fn touch_token(&self, token_hash: &[u8; 32], now: &str) -> Result<bool, StoreError> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE tokens SET last_seen_at = ?1 WHERE token_hash = ?2 AND revoked_at IS NULL",
            params![now, &token_hash[..]],
        )?;
        Ok(changed > 0)
    }

    /// Revokes active tokens whose last activity is older than `cutoff` and
    /// requeues any claimed-but-unacked deliveries they still hold.
    pub fn expire_stale_tokens(&self, cutoff: &str, now: &str) -> Result<Vec<String>, StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let stale: Vec<(Vec<u8>, String)> = {
            let mut statement = tx.prepare(
                "SELECT token_hash, role FROM tokens \
                 WHERE revoked_at IS NULL AND COALESCE(last_seen_at, issued_at) < ?1",
            )?;
            let rows = statement.query_map(params![cutoff], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (hash, _role) in &stale {
            tx.execute("UPDATE tokens SET revoked_at = ?1 WHERE token_hash = ?2", params![now, hash])?;
            tx.execute(
                "UPDATE deliveries SET state = 'unread', claimed_by = NULL, claimed_at = NULL \
                 WHERE claimed_by = ?1 AND state = 'claimed'",
                params![hash],
            )?;
        }
        tx.commit()?;
        Ok(stale.into_iter().map(|(_hash, role)| role).collect())
    }

    pub fn revoke_token(&self, token_hash: &[u8; 32], now: &str) -> Result<Option<String>, StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;

        let role: Option<String> = tx
            .query_row(
                "SELECT role FROM tokens WHERE token_hash = ?1 AND revoked_at IS NULL",
                params![&token_hash[..]],
                |row| row.get(0),
            )
            .optional()?;
        let Some(role) = role else {
            return Ok(None);
        };

        tx.execute(
            "UPDATE tokens SET revoked_at = ?1 WHERE token_hash = ?2",
            params![now, &token_hash[..]],
        )?;
        tx.execute(
            "UPDATE deliveries SET state = 'unread', claimed_by = NULL, claimed_at = NULL WHERE claimed_by = ?1 AND state = 'claimed'",
            params![&token_hash[..]],
        )?;
        tx.commit()?;
        Ok(Some(role))
    }

    /// Inserts one message plus its deliveries in a single transaction. When
    /// `message.token_hash` is present the token must still be active in the same
    /// transaction, so a revocation/takeover can't race a send; returns `None`
    /// when the token was revoked first.
    pub fn insert_message(&self, message: NewMessage<'_>, now: &str) -> Result<Option<SentMessage>, StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;

        if let Some(token_hash) = message.token_hash {
            let active: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM tokens WHERE token_hash = ?1 AND revoked_at IS NULL",
                    params![&token_hash[..]],
                    |row| row.get(0),
                )
                .optional()?;
            if active.is_none() {
                return Ok(None);
            }
        }

        let recipients: Vec<String> = if message.to_role == "*" {
            let mut statement = tx.prepare("SELECT name FROM roles WHERE name <> ?1 ORDER BY name")?;
            let rows = statement.query_map(params![message.from_role], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        } else {
            vec![message.to_role.to_owned()]
        };

        tx.execute(
            "INSERT INTO messages (from_role, to_role, subject, body, reply_to, hop, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                message.from_role,
                message.to_role,
                message.subject,
                message.body,
                message.reply_to,
                i64::from(message.hop),
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        let state = match message.mode {
            DeliveryMode::Waking => "unread",
            DeliveryMode::NeedsHuman => "needs_human",
        };
        for recipient in &recipients {
            tx.execute(
                "INSERT INTO deliveries (message_id, recipient_role, state) VALUES (?1, ?2, ?3)",
                params![id, recipient, state],
            )?;
        }

        tx.commit()?;
        Ok(Some(SentMessage { id, recipients }))
    }

    /// Only the sender or a recipient of a message may reply to it; otherwise a
    /// client could point `reply_to` at any hop-0 message to dodge the loop brake.
    pub fn message_hop_for_role(&self, id: i64, role: &str) -> Result<Option<u32>, StoreError> {
        let conn = self.lock();
        let hop: Option<i64> = conn
            .query_row(
                "SELECT m.hop FROM messages m \
                 WHERE m.id = ?1 AND (m.from_role = ?2 OR EXISTS (\
                     SELECT 1 FROM deliveries d WHERE d.message_id = m.id AND d.recipient_role = ?2\
                 ))",
                params![id, role],
                |row| row.get(0),
            )
            .optional()?;
        Ok(hop.map(|value| u32::try_from(value).unwrap_or(0)))
    }

    /// Token validation and claiming happen in one transaction: a waiter whose
    /// token was revoked/taken over can never claim the requeued mail.
    pub fn claim_unread(&self, role: &str, token_hash: &[u8; 32], now: &str) -> Result<ClaimOutcome, StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;

        let revoked_at: Option<Option<String>> = tx
            .query_row(
                "SELECT revoked_at FROM tokens WHERE token_hash = ?1",
                params![&token_hash[..]],
                |row| row.get(0),
            )
            .optional()?;
        match revoked_at {
            None => return Ok(ClaimOutcome::InvalidToken),
            Some(Some(_)) => return Ok(ClaimOutcome::Revoked),
            Some(None) => {}
        }

        let messages: Vec<Message> = {
            let mut statement = tx.prepare(
                "SELECT m.id, m.from_role, m.to_role, m.subject, m.body, m.reply_to, m.hop, m.created_at \
                 FROM messages m JOIN deliveries d ON d.message_id = m.id \
                 WHERE d.recipient_role = ?1 AND d.state = 'unread' ORDER BY m.id ASC",
            )?;
            let rows = statement.query_map(params![role], row_to_message)?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        if messages.is_empty() {
            return Ok(ClaimOutcome::Empty);
        }

        for message in &messages {
            tx.execute(
                "UPDATE deliveries SET state = 'claimed', claimed_by = ?1, claimed_at = ?2 \
                 WHERE message_id = ?3 AND recipient_role = ?4 AND state = 'unread'",
                params![&token_hash[..], now, message.id, role],
            )?;
        }

        tx.commit()?;
        Ok(ClaimOutcome::Messages(messages))
    }

    pub fn ack(&self, role: &str, token_hash: &[u8; 32], ids: &[i64], now: &str) -> Result<u32, StoreError> {
        if ids.is_empty() {
            return Ok(0);
        }

        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let mut acked = 0u32;
        for id in ids {
            let changed = tx.execute(
                "UPDATE deliveries SET state = 'acked', acked_at = ?1 \
                 WHERE recipient_role = ?2 AND claimed_by = ?3 AND state = 'claimed' AND message_id = ?4",
                params![now, role, &token_hash[..], id],
            )?;
            acked += u32::try_from(changed).unwrap_or(0);
        }

        tx.commit()?;
        Ok(acked)
    }

    pub fn read_messages(
        &self,
        role: &str,
        since_id: Option<i64>,
        limit: u32,
        query: Option<&str>,
    ) -> Result<Vec<MailboxEntry>, StoreError> {
        let conn = self.lock();
        let pattern = query.map(|value| {
            let escaped = value.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            format!("%{escaped}%")
        });
        let mut statement = conn.prepare(
            "SELECT m.id, m.from_role, m.to_role, m.subject, m.body, m.reply_to, m.hop, m.created_at, d.recipient_role, d.state \
             FROM messages m JOIN deliveries d ON d.message_id = m.id \
             WHERE d.recipient_role = ?1 \
               AND (?2 IS NULL OR m.id > ?2) \
               AND (?3 IS NULL OR m.subject LIKE ?3 ESCAPE '\\' OR m.body LIKE ?3 ESCAPE '\\') \
             ORDER BY m.id ASC LIMIT ?4",
        )?;
        let raw_rows: Vec<(Message, String, String)> = statement
            .query_map(params![role, since_id, pattern, i64::from(limit)], |row| {
                Ok((row_to_message(row)?, row.get::<_, String>(8)?, row.get::<_, String>(9)?))
            })?
            .collect::<rusqlite::Result<_>>()?;

        entries_from_raw(raw_rows)
    }

    /// Dashboard view: every delivery across roles, newest first.
    pub fn recent_entries(&self, limit: u32) -> Result<Vec<MailboxEntry>, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT m.id, m.from_role, m.to_role, m.subject, m.body, m.reply_to, m.hop, m.created_at, d.recipient_role, d.state \
             FROM messages m JOIN deliveries d ON d.message_id = m.id \
             ORDER BY m.id DESC LIMIT ?1",
        )?;
        let raw_rows: Vec<(Message, String, String)> = statement
            .query_map(params![i64::from(limit)], |row| {
                Ok((row_to_message(row)?, row.get::<_, String>(8)?, row.get::<_, String>(9)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        entries_from_raw(raw_rows)
    }

    /// Releases held (`needs_human`) mail for a role back to `unread`.
    pub fn requeue_needs_human(&self, role: &str) -> Result<u32, StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE deliveries SET state = 'unread', claimed_by = NULL, claimed_at = NULL, acked_at = NULL \
             WHERE recipient_role = ?1 AND state = 'needs_human'",
            params![role],
        )?;
        tx.commit()?;
        Ok(u32::try_from(changed).unwrap_or(0))
    }

    pub fn unread_count(&self, role: &str) -> Result<u32, StoreError> {
        let conn = self.lock();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM deliveries WHERE recipient_role = ?1 AND state = 'unread'",
            params![role],
            |row| row.get(0),
        )?;
        Ok(u32::try_from(count).unwrap_or(0))
    }

    pub fn roles(&self) -> Result<Vec<String>, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare("SELECT name FROM roles ORDER BY name")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    pub fn delivery_counts(&self, role: &str) -> Result<DeliveryCounts, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare("SELECT state, COUNT(*) FROM deliveries WHERE recipient_role = ?1 GROUP BY state")?;
        let rows = statement.query_map(params![role], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?;

        let mut counts = DeliveryCounts::default();
        for row in rows {
            let (state, count) = row?;
            let count = u32::try_from(count).unwrap_or(0);
            match state.as_str() {
                "unread" => counts.unread = count,
                "claimed" => counts.claimed = count,
                "needs_human" => counts.needs_human = count,
                "acked" => {}
                _ => return Err(StoreError::InvalidDeliveryState(state)),
            }
        }
        Ok(counts)
    }
}
