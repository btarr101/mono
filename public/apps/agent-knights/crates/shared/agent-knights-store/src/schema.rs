use agent_knights_core::CoreError;
use rusqlite::{Connection, TransactionBehavior};

use crate::error::storage_error;

pub const SCHEMA_VERSION: u32 = 1;

const MIGRATION_0001: &str = include_str!("../migrations/0001_init.sql");

pub fn apply_migrations(conn: &mut Connection) -> Result<(), CoreError> {
    let version: u32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| storage_error("read schema version", error))?;
    if version > SCHEMA_VERSION {
        return Err(storage_error(
            "schema version is newer than this build",
            format!("database version {version}, supported {SCHEMA_VERSION}"),
        ));
    }
    if version < 1 {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| storage_error("begin migration", error))?;
        tx.execute_batch(MIGRATION_0001)
            .map_err(|error| storage_error("apply migration 0001", error))?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(|error| storage_error("write schema version", error))?;
        tx.commit().map_err(|error| storage_error("commit migration", error))?;
    }
    Ok(())
}
