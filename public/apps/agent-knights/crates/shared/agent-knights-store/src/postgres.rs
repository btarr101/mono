use agent_knights_core::{
    CachedMessageAudio, CommittedGameAction, CoreError, GameId, GameListPage, GameMessage, GameMetadata, GameRecord, GameSetup,
    GameStore, GameTimeline, HistoryEvent, HistoryPage, HistoryPageRequest, HistoryPayload, ListGamesRequest, MessageAudioStore,
    MessagePage, MessagePageRequest, MessageStore, NewHistoryEvent, PriorityPromptPolicy, SeatId, SeatScope, SimulatorRevision,
    Thought, ThoughtId, ThoughtPage, ThoughtPageRequest, ThoughtRecordOutcome, ThoughtStore, TimelineSeq, ViewerRole,
    pagination::next_offset,
};
use async_trait::async_trait;
use chrono::Utc;
use sqlx::{
    Connection, PgPool, Row,
    postgres::{PgConnection, PgPoolOptions, PgRow},
};

use crate::{
    common::{
        RawGameActionRow, RawMessageRow, RawThoughtRow, RawTimelineRow, VisibilityScope, decode_thought_payload,
        format_timestamp, parse_timestamp, raw_to_game_action, raw_to_history_event, raw_to_message, raw_to_thought, to_i64,
        to_u64, to_usize, to_usize_i64, visibility_columns, visibility_scope,
    },
    dto::{GameActionPayloadDto, GameMetadataDto, GameSetupDto, HistoryPayloadDto},
    error::storage_error,
    migrations::{MIGRATIONS, SCHEMA_VERSION},
};

/// Arbitrary stable key (`"akni"` in ASCII) for the schema migration advisory lock.
const MIGRATION_LOCK_KEY: i64 = 0x616b_6e69;
/// Default number of pooled Postgres connections for the simulator process.
const DEFAULT_MAX_CONNECTIONS: u32 = 8;

pub struct PostgresStore {
    pool: PgPool,
}

impl PostgresStore {
    pub async fn connect(database_url: &str) -> Result<Self, CoreError> {
        Self::connect_with_max_connections(database_url, DEFAULT_MAX_CONNECTIONS).await
    }

    pub async fn connect_with_max_connections(database_url: &str, max_connections: u32) -> Result<Self, CoreError> {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .connect(database_url)
            .await
            .map_err(|error| storage_error("connect postgres store", error))?;
        {
            let mut conn = pool
                .acquire()
                .await
                .map_err(|error| storage_error("acquire postgres connection", error))?;
            apply_postgres_migrations(&mut conn).await?;
        }
        Ok(Self { pool })
    }

    async fn connection(&self) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, CoreError> {
        self.pool
            .acquire()
            .await
            .map_err(|error| storage_error("checkout postgres connection", error))
    }
}

async fn apply_postgres_migrations(conn: &mut PgConnection) -> Result<(), CoreError> {
    sqlx::query("SELECT pg_advisory_lock($1::bigint)")
        .bind(MIGRATION_LOCK_KEY)
        .execute(&mut *conn)
        .await
        .map_err(|error| storage_error("acquire schema migration lock", error))?;
    let result = apply_postgres_migrations_locked(conn).await;
    let _ = sqlx::query("SELECT pg_advisory_unlock($1::bigint)")
        .bind(MIGRATION_LOCK_KEY)
        .execute(&mut *conn)
        .await;
    result
}

async fn apply_postgres_migrations_locked(conn: &mut PgConnection) -> Result<(), CoreError> {
    sqlx::raw_sql("CREATE TABLE IF NOT EXISTS schema_migrations (version BIGINT PRIMARY KEY, applied_at TEXT NOT NULL)")
        .execute(&mut *conn)
        .await
        .map_err(|error| storage_error("create schema migrations table", error))?;
    let row = sqlx::query("SELECT COALESCE(MAX(version), 0)::bigint FROM schema_migrations")
        .fetch_one(&mut *conn)
        .await
        .map_err(|error| storage_error("read schema version", error))?;
    let version = to_u32(col::<i64>(&row, 0, "schema version")?, "schema version")?;
    if version > SCHEMA_VERSION {
        return Err(storage_error(
            "schema version is newer than this build",
            format!("database version {version}, supported {SCHEMA_VERSION}"),
        ));
    }
    for migration in MIGRATIONS {
        if version >= migration.version {
            continue;
        }
        let mut tx = conn.begin().await.map_err(|error| storage_error("begin migration", error))?;
        sqlx::raw_sql(migration.postgres)
            .execute(&mut *tx)
            .await
            .map_err(|error| storage_error(&format!("apply migration {:04}", migration.version), error))?;
        sqlx::query("INSERT INTO schema_migrations (version, applied_at) VALUES ($1, $2)")
            .bind(i64::from(migration.version))
            .bind(format_timestamp(Utc::now()))
            .execute(&mut *tx)
            .await
            .map_err(|error| storage_error("record migration version", error))?;
        tx.commit().await.map_err(|error| storage_error("commit migration", error))?;
    }
    Ok(())
}

fn to_u32(value: i64, context: &str) -> Result<u32, CoreError> {
    u32::try_from(value).map_err(|error| storage_error(context, error))
}

fn col<T>(row: &PgRow, index: usize, context: &str) -> Result<T, CoreError>
where
    T: for<'a> sqlx::Decode<'a, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
{
    row.try_get(index).map_err(|error| storage_error(context, error))
}

fn visibility_clause(role: ViewerRole, viewer_seat: Option<SeatId>) -> Result<(&'static str, Option<i64>), CoreError> {
    Ok(match visibility_scope(role, viewer_seat) {
        VisibilityScope::Public => (" AND visibility_type = 'public'", None),
        VisibilityScope::Seat(seat) => (
            " AND (visibility_type = 'public' OR (visibility_type = 'seat' AND visibility_seat = $2))",
            Some(to_usize_i64(seat.index(), "viewer seat")?),
        ),
        VisibilityScope::Full => ("", None),
    })
}

fn map_timeline_row(row: &PgRow) -> Result<RawTimelineRow, CoreError> {
    Ok(RawTimelineRow {
        seq: col(row, 0, "timeline seq")?,
        occurred_at: col(row, 1, "timeline occurred_at")?,
        visibility_type: col(row, 2, "timeline visibility_type")?,
        visibility_seat: col(row, 3, "timeline visibility_seat")?,
        payload_json: col(row, 4, "timeline payload_json")?,
    })
}

fn map_message_row(row: &PgRow) -> Result<RawMessageRow, CoreError> {
    Ok(RawMessageRow {
        message_id: col(row, 0, "message id")?,
        game_id: col(row, 1, "message game id")?,
        seat: col(row, 2, "message seat")?,
        player_name: col(row, 3, "message player name")?,
        text: col(row, 4, "message text")?,
        round: col(row, 5, "message round")?,
        turn: col(row, 6, "message turn")?,
        phase: col(row, 7, "message phase")?,
        created_at: col(row, 8, "message created_at")?,
    })
}

fn map_thought_row(row: &PgRow) -> Result<RawThoughtRow, CoreError> {
    Ok(RawThoughtRow {
        game_id: col(row, 0, "thought game id")?,
        seat: col(row, 1, "thought seat")?,
        thought_id: col(row, 2, "thought id")?,
        text: col(row, 3, "thought text")?,
        created_at: col(row, 4, "thought created_at")?,
    })
}

#[async_trait]
impl GameStore for PostgresStore {
    async fn save_game(&self, record: &GameRecord) -> Result<(), CoreError> {
        let metadata_json = serde_json::to_string(&GameMetadataDto::from(&record.metadata))
            .map_err(|error| storage_error("serialize game metadata", error))?;
        let setup_json = serde_json::to_string(&GameSetupDto::from(&record.setup))
            .map_err(|error| storage_error("serialize game setup", error))?;
        let mut conn = self.connection().await?;
        sqlx::query(
            "INSERT INTO games (game_id, created_at, metadata_json, setup_json) VALUES ($1, $2, $3, $4)
             ON CONFLICT(game_id) DO UPDATE SET
                 created_at = EXCLUDED.created_at,
                 metadata_json = EXCLUDED.metadata_json,
                 setup_json = EXCLUDED.setup_json",
        )
        .bind(record.metadata.game_id.to_string())
        .bind(format_timestamp(record.metadata.created_at))
        .bind(metadata_json)
        .bind(setup_json)
        .execute(&mut *conn)
        .await
        .map_err(|error| storage_error("save game record", error))?;
        Ok(())
    }

    async fn update_game_metadata(&self, metadata: &GameMetadata) -> Result<(), CoreError> {
        let metadata_json = serde_json::to_string(&GameMetadataDto::from(metadata))
            .map_err(|error| storage_error("serialize game metadata", error))?;
        let mut conn = self.connection().await?;
        let result = sqlx::query("UPDATE games SET metadata_json = $1 WHERE game_id = $2")
            .bind(metadata_json)
            .bind(metadata.game_id.to_string())
            .execute(&mut *conn)
            .await
            .map_err(|error| storage_error("update game metadata", error))?;
        if result.rows_affected() == 0 {
            return Err(CoreError::GameNotFound(metadata.game_id));
        }
        Ok(())
    }

    async fn update_game_setup(&self, game_id: GameId, setup: &GameSetup) -> Result<(), CoreError> {
        let setup_json =
            serde_json::to_string(&GameSetupDto::from(setup)).map_err(|error| storage_error("serialize game setup", error))?;
        let mut conn = self.connection().await?;
        let result = sqlx::query("UPDATE games SET setup_json = $1 WHERE game_id = $2")
            .bind(setup_json)
            .bind(game_id.to_string())
            .execute(&mut *conn)
            .await
            .map_err(|error| storage_error("update game setup", error))?;
        if result.rows_affected() == 0 {
            return Err(CoreError::GameNotFound(game_id));
        }
        Ok(())
    }

    async fn append_game_action(&self, action: &CommittedGameAction) -> Result<(), CoreError> {
        let payload_json = serde_json::to_string(&GameActionPayloadDto::from(&action.payload))
            .map_err(|error| storage_error("serialize game action payload", error))?;
        let mut conn = self.connection().await?;
        sqlx::query(
            "INSERT INTO game_actions (game_id, action_id, seat, payload_json, committed_at, simulator_revision, priority_prompt_policy)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(action.game_id.to_string())
        .bind(action.action_id.to_string())
        .bind(to_usize_i64(action.seat.index(), "game action seat")?)
        .bind(payload_json)
        .bind(format_timestamp(action.committed_at))
        .bind(action.simulator_revision.map(SimulatorRevision::label))
        .bind(action.priority_prompt_policy.map(PriorityPromptPolicy::label))
        .execute(&mut *conn)
        .await
        .map_err(|error| storage_error("append game action", error))?;
        Ok(())
    }

    async fn game_actions(&self, game_id: GameId) -> Result<Vec<CommittedGameAction>, CoreError> {
        let mut conn = self.connection().await?;
        let rows = sqlx::query(
            "SELECT game_id, action_id, seat, payload_json, committed_at, simulator_revision, priority_prompt_policy
             FROM game_actions WHERE game_id = $1 ORDER BY seq ASC",
        )
        .bind(game_id.to_string())
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| storage_error("query game actions", error))?;
        rows.iter()
            .enumerate()
            .map(|(index, row)| {
                raw_to_game_action(
                    index,
                    RawGameActionRow {
                        game_id: col(row, 0, "game action game id")?,
                        action_id: col(row, 1, "game action id")?,
                        seat: col(row, 2, "game action seat")?,
                        payload_json: col(row, 3, "game action payload")?,
                        committed_at: col(row, 4, "game action committed_at")?,
                        simulator_revision: col(row, 5, "game action simulator_revision")?,
                        priority_prompt_policy: col(row, 6, "game action priority_prompt_policy")?,
                    },
                )
            })
            .collect()
    }

    async fn remove_game_action(&self, game_id: GameId, action_id: agent_knights_core::GameActionId) -> Result<(), CoreError> {
        let mut conn = self.connection().await?;
        sqlx::query("DELETE FROM game_actions WHERE game_id = $1 AND action_id = $2")
            .bind(game_id.to_string())
            .bind(action_id.to_string())
            .execute(&mut *conn)
            .await
            .map_err(|error| storage_error("remove game action", error))?;
        Ok(())
    }

    async fn game_record(&self, game_id: GameId) -> Result<Option<GameRecord>, CoreError> {
        let mut conn = self.connection().await?;
        let row = sqlx::query("SELECT metadata_json, setup_json FROM games WHERE game_id = $1")
            .bind(game_id.to_string())
            .fetch_optional(&mut *conn)
            .await
            .map_err(|error| storage_error("read game record", error))?;
        row.map(|row| {
            let metadata_json: String = col(&row, 0, "game metadata_json")?;
            let setup_json: String = col(&row, 1, "game setup_json")?;
            let metadata_dto: GameMetadataDto =
                serde_json::from_str(&metadata_json).map_err(|error| storage_error("deserialize game metadata", error))?;
            let setup_dto: GameSetupDto =
                serde_json::from_str(&setup_json).map_err(|error| storage_error("deserialize game setup", error))?;
            Ok(GameRecord {
                metadata: GameMetadata::try_from(metadata_dto)?,
                setup: GameSetup::try_from(setup_dto)?,
            })
        })
        .transpose()
    }

    async fn games_page(&self, page: ListGamesRequest) -> Result<GameListPage, CoreError> {
        let page = ListGamesRequest::new(page.offset, page.limit)?;
        let mut conn = self.connection().await?;
        let total: i64 = col(
            &sqlx::query("SELECT COUNT(*) FROM games")
                .fetch_one(&mut *conn)
                .await
                .map_err(|error| storage_error("count games", error))?,
            0,
            "games count",
        )?;
        let total = to_usize(total, "games count")?;
        let limit = to_usize_i64(page.limit, "games page limit")?;
        let offset = to_usize_i64(page.offset, "games page offset")?;
        let rows = sqlx::query("SELECT metadata_json FROM games ORDER BY created_at DESC, game_id ASC LIMIT $1 OFFSET $2")
            .bind(limit)
            .bind(offset)
            .fetch_all(&mut *conn)
            .await
            .map_err(|error| storage_error("query games page", error))?;
        let mut games = Vec::with_capacity(rows.len());
        for row in &rows {
            let metadata_json: String = col(row, 0, "games page metadata_json")?;
            let metadata_dto: GameMetadataDto =
                serde_json::from_str(&metadata_json).map_err(|error| storage_error("deserialize game metadata", error))?;
            games.push(GameMetadata::try_from(metadata_dto)?);
        }
        Ok(GameListPage {
            games,
            total,
            next_offset: next_offset(total, page.offset, page.limit),
        })
    }
}

#[async_trait]
impl GameTimeline for PostgresStore {
    async fn append(&self, game_id: GameId, event: NewHistoryEvent) -> Result<HistoryEvent, CoreError> {
        let mut stored = append_postgres_timeline_events(self, game_id, vec![event]).await?;
        stored
            .pop()
            .ok_or_else(|| storage_error("append timeline event", "empty append result"))
    }

    async fn append_many(&self, game_id: GameId, events: Vec<NewHistoryEvent>) -> Result<Vec<HistoryEvent>, CoreError> {
        append_postgres_timeline_events(self, game_id, events).await
    }

    async fn history_page(
        &self,
        game_id: GameId,
        page: &HistoryPageRequest,
        role: ViewerRole,
        viewer_seat: Option<SeatId>,
    ) -> Result<HistoryPage, CoreError> {
        let page = HistoryPageRequest::new(page.offset, page.limit)?;
        let (visibility_filter, seat_filter) = visibility_clause(role, viewer_seat)?;
        let game_id_text = game_id.to_string();
        let mut conn = self.connection().await?;
        let count_sql = format!("SELECT COUNT(*) FROM timeline_events WHERE game_id = $1{visibility_filter}");
        let count_row = match seat_filter {
            Some(seat) => {
                sqlx::query(sqlx::AssertSqlSafe(count_sql.as_str()))
                    .bind(&game_id_text)
                    .bind(seat)
                    .fetch_one(&mut *conn)
                    .await
            }
            None => {
                sqlx::query(sqlx::AssertSqlSafe(count_sql.as_str()))
                    .bind(&game_id_text)
                    .fetch_one(&mut *conn)
                    .await
            }
        }
        .map_err(|error| storage_error("count timeline events", error))?;
        let total = to_usize(col::<i64>(&count_row, 0, "timeline event count")?, "timeline event count")?;
        let limit = to_usize_i64(page.limit, "timeline page limit")?;
        let offset = to_usize_i64(page.offset, "timeline page offset")?;
        let rows = match seat_filter {
            Some(seat) => {
                let select_sql = format!(
                    "SELECT seq, occurred_at, visibility_type, visibility_seat, payload_json
                     FROM timeline_events WHERE game_id = $1{visibility_filter}
                     ORDER BY seq ASC LIMIT $3 OFFSET $4"
                );
                sqlx::query(sqlx::AssertSqlSafe(select_sql.as_str()))
                    .bind(&game_id_text)
                    .bind(seat)
                    .bind(limit)
                    .bind(offset)
                    .fetch_all(&mut *conn)
                    .await
            }
            None => {
                let select_sql = format!(
                    "SELECT seq, occurred_at, visibility_type, visibility_seat, payload_json
                     FROM timeline_events WHERE game_id = $1{visibility_filter}
                     ORDER BY seq ASC LIMIT $2 OFFSET $3"
                );
                sqlx::query(sqlx::AssertSqlSafe(select_sql.as_str()))
                    .bind(&game_id_text)
                    .bind(limit)
                    .bind(offset)
                    .fetch_all(&mut *conn)
                    .await
            }
        }
        .map_err(|error| storage_error("query timeline page", error))?;
        let mut events = Vec::with_capacity(rows.len());
        for row in &rows {
            events.push(raw_to_history_event(map_timeline_row(row)?)?);
        }
        Ok(HistoryPage {
            events,
            total,
            next_offset: next_offset(total, page.offset, page.limit),
        })
    }

    async fn latest_thought_id(&self, scope: SeatScope) -> Result<Option<ThoughtId>, CoreError> {
        let mut conn = self.connection().await?;
        let row = sqlx::query(
            "SELECT MAX(thought_id)::bigint FROM timeline_events
             WHERE game_id = $1 AND payload_type = 'thought' AND thought_seat = $2",
        )
        .bind(scope.game_id.to_string())
        .bind(to_usize_i64(scope.seat.index(), "thought scope seat")?)
        .fetch_one(&mut *conn)
        .await
        .map_err(|error| storage_error("read latest thought id", error))?;
        let max_id: Option<i64> = col(&row, 0, "latest thought id")?;
        max_id
            .map(|id| to_u64(id, "latest thought id").map(ThoughtId::from_raw))
            .transpose()
    }

    async fn thoughts_page(&self, scope: SeatScope, page: &ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        let page = ThoughtPageRequest::new(page.after, page.limit)?;
        let after = page.after.map(|id| to_i64(id.raw(), "thought cursor")).transpose()?;
        let limit = to_usize_i64(page.limit, "thought page limit")?
            .checked_add(1)
            .ok_or_else(|| storage_error("thought page", "limit overflow"))?;
        let mut conn = self.connection().await?;
        let rows = sqlx::query(
            "SELECT payload_json FROM timeline_events
             WHERE game_id = $1 AND payload_type = 'thought' AND thought_seat = $2
               AND ($3::bigint IS NULL OR thought_id > $3)
             ORDER BY thought_id ASC LIMIT $4",
        )
        .bind(scope.game_id.to_string())
        .bind(to_usize_i64(scope.seat.index(), "thought scope seat")?)
        .bind(after)
        .bind(limit)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| storage_error("query thoughts page", error))?;
        let has_more = rows.len() > page.limit;
        let mut thoughts = Vec::with_capacity(rows.len().min(page.limit));
        for row in rows.iter().take(page.limit) {
            let payload_json: String = col(row, 0, "thought payload_json")?;
            thoughts.push(decode_thought_payload(scope.game_id, &payload_json)?);
        }
        let next = if has_more {
            thoughts.last().map(|thought| thought.thought_id)
        } else {
            None
        };
        Ok(ThoughtPage { thoughts, next })
    }

    async fn latest_thoughts(&self, scope: SeatScope, limit: usize) -> Result<Vec<Thought>, CoreError> {
        let limit = to_usize_i64(limit, "thought history limit")?;
        let mut conn = self.connection().await?;
        let rows = sqlx::query(
            "SELECT payload_json FROM timeline_events
             WHERE game_id = $1 AND payload_type = 'thought' AND thought_seat = $2
             ORDER BY thought_id DESC LIMIT $3",
        )
        .bind(scope.game_id.to_string())
        .bind(to_usize_i64(scope.seat.index(), "thought scope seat")?)
        .bind(limit)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| storage_error("query latest thoughts", error))?;
        let mut thoughts = Vec::with_capacity(rows.len());
        for row in &rows {
            let payload_json: String = col(row, 0, "thought payload_json")?;
            thoughts.push(decode_thought_payload(scope.game_id, &payload_json)?);
        }
        thoughts.reverse();
        Ok(thoughts)
    }

    async fn remove_events_after(&self, game_id: GameId, cutoff: chrono::DateTime<Utc>) -> Result<usize, CoreError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| storage_error("begin remove events", error))?;
        let cutoff = format_timestamp(cutoff);
        let game_id_text = game_id.to_string();
        let events = sqlx::query("DELETE FROM timeline_events WHERE game_id = $1 AND occurred_at > $2")
            .bind(&game_id_text)
            .bind(&cutoff)
            .execute(&mut *tx)
            .await
            .map_err(|error| storage_error("remove timeline events after cutoff", error))?
            .rows_affected();
        let thoughts = sqlx::query("DELETE FROM thoughts WHERE game_id = $1 AND created_at > $2")
            .bind(&game_id_text)
            .bind(&cutoff)
            .execute(&mut *tx)
            .await
            .map_err(|error| storage_error("remove thoughts after cutoff", error))?
            .rows_affected();
        tx.commit()
            .await
            .map_err(|error| storage_error("commit remove events", error))?;
        usize::try_from(events + thoughts).map_err(|error| storage_error("removed row count", error))
    }
}

async fn append_postgres_timeline_events(
    store: &PostgresStore,
    game_id: GameId,
    events: Vec<NewHistoryEvent>,
) -> Result<Vec<HistoryEvent>, CoreError> {
    if events.is_empty() {
        return Ok(Vec::new());
    }
    let mut tx = store
        .pool
        .begin()
        .await
        .map_err(|error| storage_error("begin timeline append", error))?;
    let stored = append_postgres_timeline_events_in_tx(&mut tx, game_id, events).await?;
    tx.commit()
        .await
        .map_err(|error| storage_error("commit timeline append", error))?;
    Ok(stored)
}

async fn append_postgres_timeline_events_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    game_id: GameId,
    events: Vec<NewHistoryEvent>,
) -> Result<Vec<HistoryEvent>, CoreError> {
    let game_id_text = game_id.to_string();
    let batch_len = i64::try_from(events.len()).map_err(|error| storage_error("timeline batch size", error))?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
        .bind(&game_id_text)
        .execute(&mut **tx)
        .await
        .map_err(|error| storage_error("lock timeline game", error))?;
    let final_seq: i64 = col(
        &sqlx::query(
            "INSERT INTO timeline_sequences (game_id, last_seq) VALUES ($1, $2)
             ON CONFLICT(game_id) DO UPDATE SET last_seq = timeline_sequences.last_seq + $2
             RETURNING last_seq",
        )
        .bind(&game_id_text)
        .bind(batch_len)
        .fetch_one(&mut **tx)
        .await
        .map_err(|error| storage_error("assign timeline seq", error))?,
        0,
        "timeline seq",
    )?;
    let first_seq = final_seq
        .checked_sub(batch_len - 1)
        .ok_or_else(|| storage_error("assign timeline seq", "sequence underflow"))?;

    let mut stored = Vec::with_capacity(events.len());
    for (index, event) in events.into_iter().enumerate() {
        let NewHistoryEvent {
            occurred_at,
            visibility,
            payload,
        } = event;
        let (visibility_type, visibility_seat) = visibility_columns(&visibility)?;
        let payload_dto = HistoryPayloadDto::from(&payload);
        let payload_json =
            serde_json::to_string(&payload_dto).map_err(|error| storage_error("serialize timeline payload", error))?;
        let payload_type = match &payload {
            HistoryPayload::Game(_) => "game",
            HistoryPayload::ThoughtRecorded(_) => "thought",
        };
        let (thought_id, thought_seat) = match &payload {
            HistoryPayload::Game(_) => (None, None),
            HistoryPayload::ThoughtRecorded(recorded) => (
                Some(to_i64(recorded.thought_id.raw(), "timeline thought id")?),
                Some(to_usize_i64(recorded.seat.index(), "timeline thought seat")?),
            ),
        };
        let seq = first_seq
            .checked_add(i64::try_from(index).map_err(|error| storage_error("timeline index", error))?)
            .ok_or_else(|| storage_error("assign timeline seq", "sequence overflow"))?;
        sqlx::query(
            "INSERT INTO timeline_events (
                game_id, seq, occurred_at, visibility_type, visibility_seat, payload_type, payload_json, thought_id, thought_seat
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(&game_id_text)
        .bind(seq)
        .bind(format_timestamp(occurred_at))
        .bind(visibility_type)
        .bind(visibility_seat)
        .bind(payload_type)
        .bind(payload_json)
        .bind(thought_id)
        .bind(thought_seat)
        .execute(&mut **tx)
        .await
        .map_err(|error| storage_error("insert timeline event", error))?;
        stored.push(HistoryEvent {
            seq: TimelineSeq::from_raw(to_u64(seq, "timeline seq")?),
            occurred_at,
            visibility,
            payload,
        });
    }
    Ok(stored)
}

#[async_trait]
impl MessageStore for PostgresStore {
    async fn append_message(&self, message: &GameMessage) -> Result<(), CoreError> {
        let mut conn = self.connection().await?;
        sqlx::query(
            "INSERT INTO messages (game_id, message_id, seat, player_name, text, round, turn, phase, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(message.game_id.to_string())
        .bind(to_i64(message.message_id.raw(), "message id")?)
        .bind(to_usize_i64(message.seat.index(), "message seat")?)
        .bind(&message.player_name)
        .bind(&message.text)
        .bind(i64::from(message.round))
        .bind(i64::from(message.turn))
        .bind(message.phase.as_deref())
        .bind(format_timestamp(message.created_at))
        .execute(&mut *conn)
        .await
        .map_err(|error| storage_error("append message", error))?;
        Ok(())
    }

    async fn messages_for_game(&self, game_id: GameId) -> Result<Vec<GameMessage>, CoreError> {
        let mut conn = self.connection().await?;
        let rows = sqlx::query(
            "SELECT message_id, game_id, seat, player_name, text, round, turn, phase, created_at
             FROM messages WHERE game_id = $1 ORDER BY message_id ASC",
        )
        .bind(game_id.to_string())
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| storage_error("query game messages", error))?;
        rows.iter().map(map_message_row).map(|row| raw_to_message(row?)).collect()
    }

    async fn message_page(&self, game_id: GameId, page: MessagePageRequest) -> Result<MessagePage, CoreError> {
        let page = page.validated()?;
        match page {
            MessagePageRequest::After { after, limit } => {
                let after = after.map(|id| to_i64(id.raw(), "message cursor")).transpose()?;
                let query_limit = to_usize_i64(limit, "message page limit")?
                    .checked_add(1)
                    .ok_or_else(|| storage_error("message page", "limit overflow"))?;
                let mut conn = self.connection().await?;
                let rows = sqlx::query(
                    "SELECT message_id, game_id, seat, player_name, text, round, turn, phase, created_at
                     FROM messages WHERE game_id = $1 AND ($2::bigint IS NULL OR message_id > $2)
                     ORDER BY message_id ASC LIMIT $3",
                )
                .bind(game_id.to_string())
                .bind(after)
                .bind(query_limit)
                .fetch_all(&mut *conn)
                .await
                .map_err(|error| storage_error("query message page", error))?;
                let mut messages = Vec::with_capacity(rows.len().min(limit));
                for row in rows.iter().take(limit) {
                    messages.push(raw_to_message(map_message_row(row)?)?);
                }
                let next = if rows.len() > limit {
                    messages.last().map(|message| message.message_id)
                } else {
                    None
                };
                Ok(MessagePage {
                    messages,
                    next,
                    round: None,
                })
            }
            MessagePageRequest::Latest { limit } => {
                let limit = to_usize_i64(limit, "message page limit")?;
                let mut conn = self.connection().await?;
                let rows = sqlx::query(
                    "SELECT message_id, game_id, seat, player_name, text, round, turn, phase, created_at
                     FROM messages WHERE game_id = $1 ORDER BY message_id DESC LIMIT $2",
                )
                .bind(game_id.to_string())
                .bind(limit)
                .fetch_all(&mut *conn)
                .await
                .map_err(|error| storage_error("query latest message page", error))?;
                let mut messages = rows
                    .iter()
                    .map(map_message_row)
                    .map(|row| raw_to_message(row?))
                    .collect::<Result<Vec<_>, _>>()?;
                messages.reverse();
                Ok(MessagePage {
                    messages,
                    next: None,
                    round: None,
                })
            }
        }
    }
}

#[async_trait]
impl ThoughtStore for PostgresStore {
    async fn append_thought(&self, thought: &Thought) -> Result<(), CoreError> {
        let mut conn = self.connection().await?;
        sqlx::query("INSERT INTO thoughts (game_id, seat, thought_id, text, created_at) VALUES ($1, $2, $3, $4, $5)")
            .bind(thought.game_id.to_string())
            .bind(to_usize_i64(thought.seat.index(), "thought seat")?)
            .bind(to_i64(thought.thought_id.raw(), "thought id")?)
            .bind(&thought.text)
            .bind(format_timestamp(thought.created_at))
            .execute(&mut *conn)
            .await
            .map_err(|error| storage_error("append thought", error))?;
        Ok(())
    }

    async fn record_thought(&self, thought: &Thought) -> Result<ThoughtRecordOutcome, CoreError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| storage_error("begin thought record", error))?;
        sqlx::query("INSERT INTO thoughts (game_id, seat, thought_id, text, created_at) VALUES ($1, $2, $3, $4, $5)")
            .bind(thought.game_id.to_string())
            .bind(to_usize_i64(thought.seat.index(), "thought seat")?)
            .bind(to_i64(thought.thought_id.raw(), "thought id")?)
            .bind(&thought.text)
            .bind(format_timestamp(thought.created_at))
            .execute(&mut *tx)
            .await
            .map_err(|error| storage_error("append thought", error))?;
        append_postgres_timeline_events_in_tx(&mut tx, thought.game_id, vec![thought.timeline_event()]).await?;
        tx.commit()
            .await
            .map_err(|error| storage_error("commit thought record", error))?;
        Ok(ThoughtRecordOutcome::Recorded)
    }

    async fn thought_page(&self, scope: SeatScope, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        let page = ThoughtPageRequest::new(page.after, page.limit)?;
        let after = page.after.map(|id| to_i64(id.raw(), "thought cursor")).transpose()?;
        let limit = to_usize_i64(page.limit, "thought page limit")?
            .checked_add(1)
            .ok_or_else(|| storage_error("thought page", "limit overflow"))?;
        let mut conn = self.connection().await?;
        let rows = sqlx::query(
            "SELECT game_id, seat, thought_id, text, created_at
             FROM thoughts WHERE game_id = $1 AND seat = $2 AND ($3::bigint IS NULL OR thought_id > $3)
             ORDER BY thought_id ASC LIMIT $4",
        )
        .bind(scope.game_id.to_string())
        .bind(to_usize_i64(scope.seat.index(), "thought scope seat")?)
        .bind(after)
        .bind(limit)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| storage_error("query thought page", error))?;
        let mut thoughts = Vec::with_capacity(rows.len().min(page.limit));
        for row in rows.iter().take(page.limit) {
            thoughts.push(raw_to_thought(map_thought_row(row)?)?);
        }
        let next = if rows.len() > page.limit {
            thoughts.last().map(|thought| thought.thought_id)
        } else {
            None
        };
        Ok(ThoughtPage { thoughts, next })
    }
}

#[async_trait]
impl MessageAudioStore for PostgresStore {
    async fn message_audio(&self, cache_key: &str) -> Result<Option<CachedMessageAudio>, CoreError> {
        let mut conn = self.connection().await?;
        let row = sqlx::query("SELECT cache_key, content_type, bytes, created_at FROM message_audio WHERE cache_key = $1")
            .bind(cache_key)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|error| storage_error("load message audio", error))?;
        let Some(row) = row else {
            return Ok(None);
        };
        let created_at: String = row.get(3);
        Ok(Some(CachedMessageAudio {
            cache_key: row.get(0),
            content_type: row.get(1),
            bytes: row.get(2),
            created_at: parse_timestamp(&created_at, "message audio created_at")?,
        }))
    }

    async fn store_message_audio(&self, audio: &CachedMessageAudio) -> Result<(), CoreError> {
        let mut conn = self.connection().await?;
        sqlx::query(
            "INSERT INTO message_audio (cache_key, content_type, bytes, created_at) VALUES ($1, $2, $3, $4)
             ON CONFLICT (cache_key) DO UPDATE SET
                 content_type = EXCLUDED.content_type,
                 bytes = EXCLUDED.bytes,
                 created_at = EXCLUDED.created_at",
        )
        .bind(&audio.cache_key)
        .bind(&audio.content_type)
        .bind(&audio.bytes)
        .bind(format_timestamp(audio.created_at))
        .execute(&mut *conn)
        .await
        .map_err(|error| storage_error("store message audio", error))?;
        Ok(())
    }
}
