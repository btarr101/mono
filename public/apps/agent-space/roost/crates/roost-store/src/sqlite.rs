use std::{
    collections::HashSet,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use fs2::FileExt;
use roost_core::prelude::*;
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::StoreError;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS agents (
    id TEXT PRIMARY KEY NOT NULL,
    display_name TEXT NOT NULL,
    role TEXT,
    instructions TEXT,
    workspace TEXT NOT NULL,
    profile TEXT,
    model TEXT,
    autostart INTEGER NOT NULL DEFAULT 0,
    zed_thread_id TEXT UNIQUE,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS agents_role_unique
    ON agents(lower(role)) WHERE role IS NOT NULL;

CREATE TABLE IF NOT EXISTS delivery_batches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    agent_id TEXT NOT NULL,
    status TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    zed_turn_id TEXT,
    error TEXT,
    created_at TEXT NOT NULL,
    dispatched_at TEXT,
    completed_at TEXT
);

CREATE TABLE IF NOT EXISTS notifications (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    agent_id TEXT NOT NULL,
    source TEXT NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    coalesce_key TEXT,
    dedupe_key TEXT,
    batch_id INTEGER,
    batch_included INTEGER,
    attempts INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS notifications_dedupe
    ON notifications(agent_id, dedupe_key) WHERE dedupe_key IS NOT NULL;
";

pub struct SqliteStore {
    conn: Mutex<Connection>,
    _lock: Option<File>,
}

const AGENT_COLUMNS: &str =
    "id, display_name, role, instructions, workspace, profile, model, autostart, zed_thread_id, created_at, updated_at";
const NOTIFICATION_COLUMNS: &str =
    "id, agent_id, source, kind, title, body, payload_json, coalesce_key, dedupe_key, attempts, created_at";
const BATCH_COLUMNS: &str = "id, agent_id, status, attempts, zed_turn_id, error, created_at, dispatched_at, completed_at";

fn lock_path_for(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|name| name.to_os_string()).unwrap_or_default();
    name.push(".lock");
    path.with_file_name(name)
}

fn row_to_agent(row: &Row<'_>) -> rusqlite::Result<Agent> {
    Ok(Agent {
        id: row.get(0)?,
        display_name: row.get(1)?,
        role: row.get(2)?,
        instructions: row.get(3)?,
        workspace: row.get(4)?,
        profile: row.get(5)?,
        model: row.get(6)?,
        autostart: row.get::<_, i64>(7)? != 0,
        zed_thread_id: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn row_to_notification(row: &Row<'_>) -> rusqlite::Result<Notification> {
    let payload_json: String = row.get(6)?;
    Ok(Notification {
        id: row.get(0)?,
        agent_id: row.get(1)?,
        source: row.get(2)?,
        kind: row.get(3)?,
        title: row.get(4)?,
        body: row.get(5)?,
        payload: serde_json::from_str(&payload_json).unwrap_or(serde_json::Value::Null),
        coalesce_key: row.get(7)?,
        dedupe_key: row.get(8)?,
        attempts: u32::try_from(row.get::<_, i64>(9)?).unwrap_or(0),
        created_at: row.get(10)?,
    })
}

struct RawBatch {
    id: i64,
    agent_id: String,
    status: String,
    attempts: i64,
    zed_turn_id: Option<String>,
    error: Option<String>,
    created_at: String,
    dispatched_at: Option<String>,
    completed_at: Option<String>,
}

fn row_to_raw_batch(row: &Row<'_>) -> rusqlite::Result<RawBatch> {
    Ok(RawBatch {
        id: row.get(0)?,
        agent_id: row.get(1)?,
        status: row.get(2)?,
        attempts: row.get(3)?,
        zed_turn_id: row.get(4)?,
        error: row.get(5)?,
        created_at: row.get(6)?,
        dispatched_at: row.get(7)?,
        completed_at: row.get(8)?,
    })
}

fn decode_batch(raw: RawBatch) -> Result<DeliveryBatch, StoreError> {
    let status = BatchStatus::parse(&raw.status).ok_or(StoreError::InvalidBatchStatus(raw.status))?;
    Ok(DeliveryBatch {
        id: raw.id,
        agent_id: raw.agent_id,
        status,
        attempts: u32::try_from(raw.attempts).unwrap_or(0),
        zed_turn_id: raw.zed_turn_id,
        error: raw.error,
        created_at: raw.created_at,
        dispatched_at: raw.dispatched_at,
        completed_at: raw.completed_at,
    })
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

    pub fn open_in_memory() -> Result<Self, StoreError> { Self::init(Connection::open_in_memory()?, None) }

    fn init(conn: Connection, lock: Option<File>) -> Result<Self, StoreError> {
        conn.busy_timeout(Duration::from_millis(5000))?;
        let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch(
            "DROP TABLE IF EXISTS deliveries; DROP TABLE IF EXISTS messages; \
             DROP TABLE IF EXISTS tokens; DROP TABLE IF EXISTS roles;",
        )?;
        Ok(Self {
            conn: Mutex::new(conn),
            _lock: lock,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> { self.conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) }

    pub fn insert_agent(&self, agent: &NewAgent, now: &str) -> Result<Agent, StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        if let Some(role) = agent.role.as_deref() {
            let taken: Option<String> = tx
                .query_row(
                    "SELECT id FROM agents WHERE role IS NOT NULL AND lower(role) = lower(?1)",
                    params![role],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(existing) = taken {
                return Err(StoreError::RoleInUse(format!(
                    "{role} is already assigned to agent {existing}"
                )));
            }
        }
        tx.execute(
            "INSERT INTO agents (id, display_name, role, instructions, workspace, profile, model, autostart, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                &agent.id,
                &agent.display_name,
                agent.role.as_deref(),
                agent.instructions.as_deref(),
                &agent.workspace,
                agent.profile.as_deref(),
                agent.model.as_deref(),
                i64::from(agent.autostart),
                now,
            ],
        )?;
        let stored = tx.query_row(
            &format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id = ?1"),
            params![&agent.id],
            row_to_agent,
        )?;
        tx.commit()?;
        Ok(stored)
    }

    pub fn list_agents(&self) -> Result<Vec<Agent>, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare(&format!("SELECT {AGENT_COLUMNS} FROM agents ORDER BY id"))?;
        let rows = statement.query_map([], row_to_agent)?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    pub fn find_agent(&self, id: &str) -> Result<Option<Agent>, StoreError> {
        let conn = self.lock();
        let agent = conn
            .query_row(
                &format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id = ?1"),
                params![id],
                row_to_agent,
            )
            .optional()?;
        Ok(agent)
    }

    pub fn find_agent_by_role(&self, role: &str) -> Result<Option<Agent>, StoreError> {
        let conn = self.lock();
        let agent = conn
            .query_row(
                &format!("SELECT {AGENT_COLUMNS} FROM agents WHERE role IS NOT NULL AND lower(role) = lower(?1)"),
                params![role],
                row_to_agent,
            )
            .optional()?;
        Ok(agent)
    }

    pub fn find_agent_by_thread(&self, thread_id: &str) -> Result<Option<Agent>, StoreError> {
        let conn = self.lock();
        let agent = conn
            .query_row(
                &format!("SELECT {AGENT_COLUMNS} FROM agents WHERE zed_thread_id = ?1"),
                params![thread_id],
                row_to_agent,
            )
            .optional()?;
        Ok(agent)
    }

    pub fn set_agent_thread(&self, id: &str, thread_id: Option<&str>, now: &str) -> Result<(), StoreError> {
        let conn = self.lock();
        conn.execute(
            "UPDATE agents SET zed_thread_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![thread_id, now, id],
        )?;
        Ok(())
    }

    /// Removes the agent and its queued work. Conversation state stays in Zed.
    pub fn delete_agent(&self, id: &str) -> Result<bool, StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM notifications WHERE agent_id = ?1", params![id])?;
        tx.execute("DELETE FROM delivery_batches WHERE agent_id = ?1", params![id])?;
        let changed = tx.execute("DELETE FROM agents WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(changed > 0)
    }

    pub fn insert_notification(&self, notification: &NewNotification, now: &str) -> Result<(Notification, bool), StoreError> {
        let payload_json = serde_json::to_string(&notification.payload)?;
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        if let Some(dedupe_key) = notification.dedupe_key.as_deref() {
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT id FROM notifications WHERE agent_id = ?1 AND dedupe_key = ?2",
                    params![&notification.agent_id, dedupe_key],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(id) = existing {
                let note = tx.query_row(
                    &format!("SELECT {NOTIFICATION_COLUMNS} FROM notifications WHERE id = ?1"),
                    params![id],
                    row_to_notification,
                )?;
                tx.commit()?;
                return Ok((note, true));
            }
        }
        tx.execute(
            "INSERT INTO notifications (agent_id, source, kind, title, body, payload_json, coalesce_key, dedupe_key, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                &notification.agent_id,
                &notification.source,
                &notification.kind,
                &notification.title,
                &notification.body,
                &payload_json,
                notification.coalesce_key.as_deref(),
                notification.dedupe_key.as_deref(),
                now,
            ],
        )?;
        let id = tx.last_insert_rowid();
        let note = tx.query_row(
            &format!("SELECT {NOTIFICATION_COLUMNS} FROM notifications WHERE id = ?1"),
            params![id],
            row_to_notification,
        )?;
        tx.commit()?;
        Ok((note, false))
    }

    pub fn notifications_for_agent(&self, agent_id: &str, limit: u32) -> Result<Vec<Notification>, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare(&format!(
            "SELECT {NOTIFICATION_COLUMNS} FROM notifications WHERE agent_id = ?1 ORDER BY id DESC LIMIT ?2"
        ))?;
        let rows = statement.query_map(params![agent_id, i64::from(limit)], row_to_notification)?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    pub fn unbatched_notifications(&self, agent_id: &str, limit: u32) -> Result<Vec<Notification>, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare(&format!(
            "SELECT {NOTIFICATION_COLUMNS} FROM notifications WHERE agent_id = ?1 AND batch_id IS NULL ORDER BY id ASC LIMIT ?2"
        ))?;
        let rows = statement.query_map(params![agent_id, i64::from(limit)], row_to_notification)?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    pub fn queue_depth(&self, agent_id: &str) -> Result<u32, StoreError> {
        let conn = self.lock();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM notifications WHERE agent_id = ?1 AND batch_id IS NULL",
            params![agent_id],
            |row| row.get(0),
        )?;
        Ok(u32::try_from(count).unwrap_or(0))
    }

    pub fn pending_batch(&self, agent_id: &str) -> Result<Option<(DeliveryBatch, Vec<Notification>)>, StoreError> {
        let conn = self.lock();
        let raw = conn
            .query_row(
                &format!(
                    "SELECT {BATCH_COLUMNS} FROM delivery_batches WHERE agent_id = ?1 AND status = 'pending' ORDER BY id DESC LIMIT 1"
                ),
                params![agent_id],
                row_to_raw_batch,
            )
            .optional()?;
        let Some(raw) = raw else {
            return Ok(None);
        };
        let batch = decode_batch(raw)?;
        let mut statement = conn.prepare(&format!(
            "SELECT {NOTIFICATION_COLUMNS} FROM notifications WHERE batch_id = ?1 AND batch_included = 1 ORDER BY id ASC"
        ))?;
        let rows = statement.query_map(params![batch.id], row_to_notification)?;
        let notifications = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Some((batch, notifications)))
    }

    pub fn in_flight_batch(&self, agent_id: &str) -> Result<Option<DeliveryBatch>, StoreError> {
        let conn = self.lock();
        let raw = conn
            .query_row(
                &format!(
                    "SELECT {BATCH_COLUMNS} FROM delivery_batches WHERE agent_id = ?1 AND status = 'dispatched' ORDER BY id DESC LIMIT 1"
                ),
                params![agent_id],
                row_to_raw_batch,
            )
            .optional()?;
        raw.map(decode_batch).transpose()
    }

    /// Creates a pending batch. `consumed` notifications are attached to it;
    /// only `rendered` ones appear in the prompt digest (coalesced duplicates
    /// are consumed silently).
    pub fn create_batch(
        &self,
        agent_id: &str,
        rendered: &[i64],
        consumed: &[i64],
        now: &str,
    ) -> Result<DeliveryBatch, StoreError> {
        let rendered_ids: HashSet<i64> = rendered.iter().copied().collect();
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO delivery_batches (agent_id, status, created_at) VALUES (?1, 'pending', ?2)",
            params![agent_id, now],
        )?;
        let batch_id = tx.last_insert_rowid();
        for id in consumed {
            tx.execute(
                "UPDATE notifications SET batch_id = ?1, batch_included = ?2 \
                 WHERE id = ?3 AND agent_id = ?4 AND batch_id IS NULL",
                params![batch_id, i64::from(rendered_ids.contains(id)), id, agent_id],
            )?;
        }
        let raw = tx.query_row(
            &format!("SELECT {BATCH_COLUMNS} FROM delivery_batches WHERE id = ?1"),
            params![batch_id],
            row_to_raw_batch,
        )?;
        tx.commit()?;
        decode_batch(raw)
    }

    pub fn mark_batch_dispatched(&self, batch_id: i64, turn_id: Option<&str>, now: &str) -> Result<(), StoreError> {
        let conn = self.lock();
        conn.execute(
            "UPDATE delivery_batches SET status = 'dispatched', dispatched_at = ?1, zed_turn_id = ?2, attempts = attempts + 1 \
             WHERE id = ?3 AND status = 'pending'",
            params![now, turn_id, batch_id],
        )?;
        Ok(())
    }

    pub fn complete_batch(&self, batch_id: i64, now: &str) -> Result<(), StoreError> {
        let conn = self.lock();
        conn.execute(
            "UPDATE delivery_batches SET status = 'completed', completed_at = ?1 WHERE id = ?2 AND status = 'dispatched'",
            params![now, batch_id],
        )?;
        Ok(())
    }

    /// Marks the batch failed and returns its notifications to the queue with
    /// an incremented attempt count so a later dispatch can retry them.
    pub fn fail_batch(&self, batch_id: i64, error: &str, now: &str) -> Result<u32, StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let requeued: i64 = tx.query_row(
            "SELECT COUNT(*) FROM notifications WHERE batch_id = ?1",
            params![batch_id],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE delivery_batches SET status = 'failed', error = ?1, completed_at = ?2 WHERE id = ?3",
            params![error, now, batch_id],
        )?;
        tx.execute(
            "UPDATE notifications SET batch_id = NULL, batch_included = NULL, attempts = attempts + 1 WHERE batch_id = ?1",
            params![batch_id],
        )?;
        tx.commit()?;
        Ok(u32::try_from(requeued).unwrap_or(0))
    }

    pub fn batch_notifications(&self, batch_id: i64) -> Result<Vec<Notification>, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare(&format!(
            "SELECT {NOTIFICATION_COLUMNS} FROM notifications WHERE batch_id = ?1 AND batch_included = 1 ORDER BY id ASC"
        ))?;
        let rows = statement.query_map(params![batch_id], row_to_notification)?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }

    pub fn list_batches(&self, agent_id: &str, limit: u32) -> Result<Vec<DeliveryBatch>, StoreError> {
        let conn = self.lock();
        let mut statement = conn.prepare(&format!(
            "SELECT {BATCH_COLUMNS} FROM delivery_batches WHERE agent_id = ?1 ORDER BY id DESC LIMIT ?2"
        ))?;
        let rows = statement.query_map(params![agent_id, i64::from(limit)], row_to_raw_batch)?;
        let raw_batches = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        raw_batches.into_iter().map(decode_batch).collect()
    }
}
