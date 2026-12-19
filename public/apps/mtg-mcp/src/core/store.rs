use std::{
    str::FromStr,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sqlx::{
    Row,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions},
};

use super::game::GameSummary;

pub struct SqliteStore {
    pool: SqlitePool,
}

#[async_trait]
pub trait SimulationStore: Send + Sync {
    async fn insert_simulation(&self, id: &str, config_json: &str) -> Result<()>;
    async fn get_simulation(&self, id: &str) -> Result<Option<SimulationRow>>;
    async fn update_simulation_status(&self, id: &str, status: &str, error: Option<&str>) -> Result<()>;
    async fn simulations_to_resume(&self) -> Result<Vec<String>>;
    async fn game_exists(&self, simulation_id: &str, game_index: u32) -> Result<bool>;
    async fn insert_game(&self, game: &StoredGame) -> Result<()>;
    async fn list_games(&self, simulation_id: &str) -> Result<Vec<GameRow>>;
    async fn get_game(&self, id: &str) -> Result<Option<GameRow>>;
    async fn insert_interactive_game(&self, id: &str, setup_json: &str) -> Result<()>;
    async fn save_interactive_decisions(&self, id: &str, decisions_json: &str) -> Result<()>;
    async fn update_interactive_status(
        &self,
        id: &str,
        status: &str,
        summary_json: Option<&str>,
        error: Option<&str>,
    ) -> Result<()>;
    async fn get_interactive_game(&self, id: &str) -> Result<Option<InteractiveGameRow>>;
    async fn interactive_games_to_resume(&self) -> Result<Vec<InteractiveGameRow>>;
}

#[derive(Clone, Debug)]
pub struct SimulationRow {
    pub id: String,
    pub status: String,
    pub config_json: String,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredGame {
    pub id: String,
    pub simulation_id: String,
    pub game_index: u32,
    pub seed: u64,
    pub summary: GameSummary,
    pub log_json: String,
}

#[derive(Clone, Debug)]
pub struct GameRow {
    pub id: String,
    pub simulation_id: String,
    pub game_index: u32,
    pub seed: u64,
    pub summary_json: String,
    pub log_json: String,
}

#[derive(Clone, Debug)]
pub struct InteractiveGameRow {
    pub id: String,
    pub setup_json: String,
    pub decisions_json: String,
    pub status: String,
    pub summary_json: Option<String>,
    pub error: Option<String>,
}

impl SqliteStore {
    pub async fn connect(database_url: &str) -> Result<Self> {
        let options = SqliteConnectOptions::from_str(database_url)
            .with_context(|| format!("parse sqlite database URL {database_url}"))?
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await
            .with_context(|| format!("connect sqlite database {database_url}"))?;

        for statement in [
            "CREATE TABLE IF NOT EXISTS simulations (
                id TEXT PRIMARY KEY,
                status TEXT NOT NULL,
                config_json TEXT NOT NULL,
                error TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            )",
            "CREATE TABLE IF NOT EXISTS games (
                id TEXT PRIMARY KEY,
                simulation_id TEXT NOT NULL,
                game_index INTEGER NOT NULL,
                seed INTEGER NOT NULL,
                summary_json TEXT NOT NULL,
                log_json TEXT NOT NULL,
                FOREIGN KEY(simulation_id) REFERENCES simulations(id),
                UNIQUE(simulation_id, game_index)
            )",
            "CREATE INDEX IF NOT EXISTS idx_games_simulation ON games(simulation_id, game_index)",
            "CREATE TABLE IF NOT EXISTS interactive_games (
                id TEXT PRIMARY KEY,
                setup_json TEXT NOT NULL,
                decisions_json TEXT NOT NULL,
                status TEXT NOT NULL,
                summary_json TEXT,
                error TEXT,
                updated_at INTEGER NOT NULL
            )",
        ] {
            sqlx::query(statement)
                .execute(&pool)
                .await
                .context("initialize sqlite schema")?;
        }

        Ok(Self { pool })
    }
}

#[async_trait]
impl SimulationStore for SqliteStore {
    async fn insert_simulation(&self, id: &str, config_json: &str) -> Result<()> {
        let now = unix_timestamp();
        sqlx::query(
            "INSERT INTO simulations (id, status, config_json, created_at, updated_at)
             VALUES (?1, 'pending', ?2, ?3, ?3)",
        )
        .bind(id)
        .bind(config_json)
        .bind(now)
        .execute(&self.pool)
        .await
        .context("insert simulation")?;
        Ok(())
    }

    async fn get_simulation(&self, id: &str) -> Result<Option<SimulationRow>> {
        let row = sqlx::query(
            "SELECT id, status, config_json, error, created_at, updated_at
             FROM simulations WHERE id = ?1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .context("get simulation")?;

        row.map(|row| {
            Ok(SimulationRow {
                id: row.try_get("id")?,
                status: row.try_get("status")?,
                config_json: row.try_get("config_json")?,
                error: row.try_get("error")?,
                created_at: row.try_get("created_at")?,
                updated_at: row.try_get("updated_at")?,
            })
        })
        .transpose()
    }

    async fn update_simulation_status(&self, id: &str, status: &str, error: Option<&str>) -> Result<()> {
        let now = unix_timestamp();
        sqlx::query("UPDATE simulations SET status = ?1, error = ?2, updated_at = ?3 WHERE id = ?4")
            .bind(status)
            .bind(error)
            .bind(now)
            .bind(id)
            .execute(&self.pool)
            .await
            .context("update simulation status")?;
        Ok(())
    }

    async fn simulations_to_resume(&self) -> Result<Vec<String>> {
        sqlx::query_scalar("SELECT id FROM simulations WHERE status IN ('pending', 'running') ORDER BY created_at")
            .fetch_all(&self.pool)
            .await
            .context("list resumable simulations")
    }

    async fn game_exists(&self, simulation_id: &str, game_index: u32) -> Result<bool> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM games WHERE simulation_id = ?1 AND game_index = ?2")
            .bind(simulation_id)
            .bind(game_index as i64)
            .fetch_one(&self.pool)
            .await
            .context("check stored game")?;
        Ok(count > 0)
    }

    async fn insert_game(&self, game: &StoredGame) -> Result<()> {
        let summary_json = serde_json::to_string(&game.summary)?;
        sqlx::query(
            "INSERT OR REPLACE INTO games
                (id, simulation_id, game_index, seed, summary_json, log_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .bind(&game.id)
        .bind(&game.simulation_id)
        .bind(game.game_index as i64)
        .bind(game.seed as i64)
        .bind(summary_json)
        .bind(&game.log_json)
        .execute(&self.pool)
        .await
        .context("insert game")?;
        Ok(())
    }

    async fn list_games(&self, simulation_id: &str) -> Result<Vec<GameRow>> {
        let rows = sqlx::query(
            "SELECT id, simulation_id, game_index, seed, summary_json, log_json
             FROM games WHERE simulation_id = ?1 ORDER BY game_index",
        )
        .bind(simulation_id)
        .fetch_all(&self.pool)
        .await
        .context("list simulation games")?;

        rows.into_iter().map(game_row).collect()
    }

    async fn get_game(&self, id: &str) -> Result<Option<GameRow>> {
        let row = sqlx::query(
            "SELECT id, simulation_id, game_index, seed, summary_json, log_json
             FROM games WHERE id = ?1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .context("get game")?;

        row.map(game_row).transpose()
    }

    async fn insert_interactive_game(&self, id: &str, setup_json: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO interactive_games (id, setup_json, decisions_json, status, updated_at)
             VALUES (?1, ?2, '[]', 'running', ?3)",
        )
        .bind(id)
        .bind(setup_json)
        .bind(unix_timestamp())
        .execute(&self.pool)
        .await
        .context("insert interactive game")?;
        Ok(())
    }

    async fn save_interactive_decisions(&self, id: &str, decisions_json: &str) -> Result<()> {
        sqlx::query("UPDATE interactive_games SET decisions_json = ?1, updated_at = ?2 WHERE id = ?3")
            .bind(decisions_json)
            .bind(unix_timestamp())
            .bind(id)
            .execute(&self.pool)
            .await
            .context("save interactive decisions")?;
        Ok(())
    }

    async fn update_interactive_status(
        &self,
        id: &str,
        status: &str,
        summary_json: Option<&str>,
        error: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE interactive_games
             SET status = ?1, summary_json = ?2, error = ?3, updated_at = ?4
             WHERE id = ?5",
        )
        .bind(status)
        .bind(summary_json)
        .bind(error)
        .bind(unix_timestamp())
        .bind(id)
        .execute(&self.pool)
        .await
        .context("update interactive status")?;
        Ok(())
    }

    async fn get_interactive_game(&self, id: &str) -> Result<Option<InteractiveGameRow>> {
        let row = sqlx::query(
            "SELECT id, setup_json, decisions_json, status, summary_json, error
             FROM interactive_games WHERE id = ?1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .context("get interactive game")?;

        row.map(|row| {
            Ok(InteractiveGameRow {
                id: row.try_get("id")?,
                setup_json: row.try_get("setup_json")?,
                decisions_json: row.try_get("decisions_json")?,
                status: row.try_get("status")?,
                summary_json: row.try_get("summary_json")?,
                error: row.try_get("error")?,
            })
        })
        .transpose()
    }

    async fn interactive_games_to_resume(&self) -> Result<Vec<InteractiveGameRow>> {
        let rows = sqlx::query(
            "SELECT id, setup_json, decisions_json, status, summary_json, error
             FROM interactive_games WHERE status IN ('running', 'stalled') ORDER BY updated_at",
        )
        .fetch_all(&self.pool)
        .await
        .context("list resumable interactive games")?;

        rows.into_iter()
            .map(|row| {
                Ok(InteractiveGameRow {
                    id: row.try_get("id")?,
                    setup_json: row.try_get("setup_json")?,
                    decisions_json: row.try_get("decisions_json")?,
                    status: row.try_get("status")?,
                    summary_json: row.try_get("summary_json")?,
                    error: row.try_get("error")?,
                })
            })
            .collect()
    }
}

fn game_row(row: sqlx::sqlite::SqliteRow) -> Result<GameRow> {
    Ok(GameRow {
        id: row.try_get("id")?,
        simulation_id: row.try_get("simulation_id")?,
        game_index: row.try_get::<i64, _>("game_index")? as u32,
        seed: row.try_get::<i64, _>("seed")? as u64,
        summary_json: row.try_get("summary_json")?,
        log_json: row.try_get("log_json")?,
    })
}

pub fn unix_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}
