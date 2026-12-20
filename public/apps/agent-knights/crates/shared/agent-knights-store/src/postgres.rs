use std::str::FromStr;

use agent_knights_core::{
    CommittedGameAction, CoreError, GameActionPayload, GameId, GameListPage, GameMessage, GameMetadata, GameRecord, GameStore,
    GameTimeline, HistoryEvent, HistoryPage, HistoryPageRequest, HistoryPayload, ListGamesRequest, MessagePage,
    MessagePageRequest, MessageStore, NewHistoryEvent, PriorityPromptPolicy, SeatId, SeatScope, SimulatorRevision, Thought,
    ThoughtId, ThoughtPage, ThoughtPageRequest, ThoughtStore, TimelineSeq, ViewerRole, pagination::next_offset,
};
use chrono::Utc;
use postgres::{Client, Config, NoTls, Row};
use r2d2_postgres::{
    PostgresConnectionManager,
    r2d2::{Pool, PooledConnection},
};

use crate::{
    common::{
        RawMessageRow, RawThoughtRow, RawTimelineRow, decode_thought_payload, format_timestamp, parse_timestamp,
        raw_to_history_event, raw_to_message, raw_to_thought, to_i64, to_u64, to_usize, to_usize_i64, visibility_columns,
    },
    dto::{GameActionPayloadDto, GameMetadataDto, GameSetupDto, HistoryPayloadDto},
    error::storage_error,
    schema::SCHEMA_VERSION,
};

const MIGRATION_0001: &str = include_str!("../migrations/postgres/0001_init.sql");
const MIGRATION_0002: &str = include_str!("../migrations/postgres/0002_message_round.sql");
const MIGRATION_0003: &str = include_str!("../migrations/postgres/0003_action_simulator_revision.sql");

/// Arbitrary stable key (`"akni"` in ASCII) for the schema migration advisory lock.
const MIGRATION_LOCK_KEY: i64 = 0x616b_6e69;
/// Default number of pooled Postgres connections for the simulator process.
const DEFAULT_MAX_CONNECTIONS: u32 = 8;

type PostgresPool = Pool<PostgresConnectionManager<NoTls>>;

pub struct PostgresStore {
    pool: PostgresPool,
}

impl PostgresStore {
    pub fn connect(database_url: &str) -> Result<Self, CoreError> {
        Self::connect_with_max_connections(database_url, DEFAULT_MAX_CONNECTIONS)
    }

    pub fn connect_with_max_connections(database_url: &str, max_connections: u32) -> Result<Self, CoreError> {
        let config: Config = database_url
            .parse()
            .map_err(|error| storage_error("parse postgres database url", error))?;
        let manager = PostgresConnectionManager::new(config, NoTls);
        let pool = Pool::builder()
            .max_size(max_connections)
            .build(manager)
            .map_err(|error| storage_error("build postgres connection pool", error))?;
        {
            let mut conn = pool.get().map_err(|error| storage_error("get postgres connection", error))?;
            apply_postgres_migrations(&mut conn)?;
        }
        Ok(Self { pool })
    }

    fn connection(&self) -> Result<PooledConnection<PostgresConnectionManager<NoTls>>, CoreError> {
        self.pool
            .get()
            .map_err(|error| storage_error("checkout postgres connection", error))
    }
}

fn apply_postgres_migrations(client: &mut Client) -> Result<(), CoreError> {
    client
        .query_one("SELECT pg_advisory_lock($1::bigint)", &[&MIGRATION_LOCK_KEY])
        .map_err(|error| storage_error("acquire schema migration lock", error))?;
    let result = apply_postgres_migrations_locked(client);
    let _ = client.query_one("SELECT pg_advisory_unlock($1::bigint)", &[&MIGRATION_LOCK_KEY]);
    result
}

fn apply_postgres_migrations_locked(client: &mut Client) -> Result<(), CoreError> {
    client
        .batch_execute("CREATE TABLE IF NOT EXISTS schema_migrations (version BIGINT PRIMARY KEY, applied_at TEXT NOT NULL)")
        .map_err(|error| storage_error("create schema migrations table", error))?;
    let row = client
        .query_one("SELECT COALESCE(MAX(version), 0)::bigint FROM schema_migrations", &[])
        .map_err(|error| storage_error("read schema version", error))?;
    let version = to_u32(row.get::<_, i64>(0), "schema version")?;
    if version > SCHEMA_VERSION {
        return Err(storage_error(
            "schema version is newer than this build",
            format!("database version {version}, supported {SCHEMA_VERSION}"),
        ));
    }
    let migrations: [(u32, &str); 3] = [(1, MIGRATION_0001), (2, MIGRATION_0002), (3, MIGRATION_0003)];
    for (migration_version, sql) in migrations {
        if version >= migration_version {
            continue;
        }
        let mut tx = client
            .transaction()
            .map_err(|error| storage_error("begin migration", error))?;
        tx.batch_execute(sql)
            .map_err(|error| storage_error(&format!("apply migration {migration_version:04}"), error))?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES ($1, $2)",
            &[&i64::from(migration_version), &format_timestamp(Utc::now())],
        )
        .map_err(|error| storage_error("record migration version", error))?;
        tx.commit().map_err(|error| storage_error("commit migration", error))?;
    }
    Ok(())
}

fn to_u32(value: i64, context: &str) -> Result<u32, CoreError> {
    u32::try_from(value).map_err(|error| storage_error(context, error))
}

fn visibility_clause(role: ViewerRole, viewer_seat: Option<SeatId>) -> Result<(&'static str, Option<i64>), CoreError> {
    Ok(match role {
        ViewerRole::Public => (" AND visibility_type = 'public'", None),
        ViewerRole::Seat => match viewer_seat {
            Some(seat) => (
                " AND (visibility_type = 'public' OR (visibility_type = 'seat' AND visibility_seat = $2))",
                Some(to_usize_i64(seat.index(), "viewer seat")?),
            ),
            None => (" AND visibility_type = 'public'", None),
        },
        ViewerRole::Spectator | ViewerRole::Admin => ("", None),
    })
}

fn map_timeline_row(row: &Row) -> RawTimelineRow {
    RawTimelineRow {
        seq: row.get(0),
        occurred_at: row.get(1),
        visibility_type: row.get(2),
        visibility_seat: row.get(3),
        payload_json: row.get(4),
    }
}

fn map_message_row(row: &Row) -> RawMessageRow {
    RawMessageRow {
        message_id: row.get(0),
        game_id: row.get(1),
        seat: row.get(2),
        player_name: row.get(3),
        text: row.get(4),
        round: row.get(5),
        turn: row.get(6),
        phase: row.get(7),
        created_at: row.get(8),
    }
}

fn map_thought_row(row: &Row) -> RawThoughtRow {
    RawThoughtRow {
        game_id: row.get(0),
        seat: row.get(1),
        thought_id: row.get(2),
        text: row.get(3),
        created_at: row.get(4),
    }
}

impl GameStore for PostgresStore {
    fn save_game(&self, record: &GameRecord) -> Result<(), CoreError> {
        let metadata_json = serde_json::to_string(&GameMetadataDto::from(&record.metadata))
            .map_err(|error| storage_error("serialize game metadata", error))?;
        let setup_json = serde_json::to_string(&GameSetupDto::from(&record.setup))
            .map_err(|error| storage_error("serialize game setup", error))?;
        let mut conn = self.connection()?;
        conn.execute(
            "INSERT INTO games (game_id, created_at, metadata_json, setup_json) VALUES ($1, $2, $3, $4)
             ON CONFLICT(game_id) DO UPDATE SET
                 created_at = EXCLUDED.created_at,
                 metadata_json = EXCLUDED.metadata_json,
                 setup_json = EXCLUDED.setup_json",
            &[
                &record.metadata.game_id.to_string(),
                &format_timestamp(record.metadata.created_at),
                &metadata_json,
                &setup_json,
            ],
        )
        .map_err(|error| storage_error("save game record", error))?;
        Ok(())
    }

    fn update_game_metadata(&self, metadata: &GameMetadata) -> Result<(), CoreError> {
        let metadata_json = serde_json::to_string(&GameMetadataDto::from(metadata))
            .map_err(|error| storage_error("serialize game metadata", error))?;
        let mut conn = self.connection()?;
        let changed = conn
            .execute(
                "UPDATE games SET metadata_json = $1 WHERE game_id = $2",
                &[&metadata_json, &metadata.game_id.to_string()],
            )
            .map_err(|error| storage_error("update game metadata", error))?;
        if changed == 0 {
            return Err(CoreError::GameNotFound(metadata.game_id));
        }
        Ok(())
    }

    fn append_game_action(&self, action: &CommittedGameAction) -> Result<(), CoreError> {
        let payload_json = serde_json::to_string(&GameActionPayloadDto::from(&action.payload))
            .map_err(|error| storage_error("serialize game action payload", error))?;
        let mut conn = self.connection()?;
        conn.execute(
            "INSERT INTO game_actions (game_id, action_id, seat, payload_json, committed_at, simulator_revision, priority_prompt_policy)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
            &[
                &action.game_id.to_string(),
                &action.action_id.to_string(),
                &to_usize_i64(action.seat.index(), "game action seat")?,
                &payload_json,
                &format_timestamp(action.committed_at),
                &action.simulator_revision.map(SimulatorRevision::label),
                &action.priority_prompt_policy.map(PriorityPromptPolicy::label),
            ],
        )
        .map_err(|error| storage_error("append game action", error))?;
        Ok(())
    }

    fn game_actions(&self, game_id: GameId) -> Result<Vec<CommittedGameAction>, CoreError> {
        let mut conn = self.connection()?;
        let rows = conn
            .query(
                "SELECT game_id, action_id, seat, payload_json, committed_at, simulator_revision, priority_prompt_policy
                 FROM game_actions WHERE game_id = $1 ORDER BY seq ASC",
                &[&game_id.to_string()],
            )
            .map_err(|error| storage_error("query game actions", error))?;
        let mut actions = Vec::with_capacity(rows.len());
        for (index, row) in rows.iter().enumerate() {
            let raw_game_id: String = row.get(0);
            let raw_action_id: String = row.get(1);
            let raw_seat: i64 = row.get(2);
            let payload_json: String = row.get(3);
            let committed_at: String = row.get(4);
            let raw_revision: Option<String> = row.get(5);
            let raw_policy: Option<String> = row.get(6);
            let payload_dto: GameActionPayloadDto =
                serde_json::from_str(&payload_json).map_err(|error| storage_error("deserialize game action payload", error))?;
            let simulator_revision = raw_revision
                .map(|label| {
                    SimulatorRevision::parse(&label).ok_or_else(|| CoreError::GameNotReplayable {
                        reason: format!(
                            "action {index} requires unsupported simulator revision '{label}' (this build supports {})",
                            SimulatorRevision::ALL.map(SimulatorRevision::label).join(", ")
                        ),
                    })
                })
                .transpose()?;
            let priority_prompt_policy = raw_policy
                .map(|label| {
                    PriorityPromptPolicy::parse(&label).ok_or_else(|| CoreError::GameNotReplayable {
                        reason: format!("action {index} has unsupported prompt policy '{label}'"),
                    })
                })
                .transpose()?;
            actions.push(CommittedGameAction {
                game_id: GameId::from_str(&raw_game_id).map_err(|error| storage_error("parse game action game id", error))?,
                action_id: agent_knights_core::GameActionId::from_str(&raw_action_id)
                    .map_err(|error| storage_error("parse game action id", error))?,
                seat: SeatId::from_index(to_usize(raw_seat, "game action seat")?),
                payload: GameActionPayload::try_from(payload_dto)?,
                committed_at: parse_timestamp(&committed_at, "game action committed_at")?,
                simulator_revision,
                priority_prompt_policy,
            });
        }
        Ok(actions)
    }

    fn remove_game_action(&self, game_id: GameId, action_id: agent_knights_core::GameActionId) -> Result<(), CoreError> {
        let mut conn = self.connection()?;
        conn.execute(
            "DELETE FROM game_actions WHERE game_id = $1 AND action_id = $2",
            &[&game_id.to_string(), &action_id.to_string()],
        )
        .map_err(|error| storage_error("remove game action", error))?;
        Ok(())
    }

    fn game_record(&self, game_id: GameId) -> Result<Option<GameRecord>, CoreError> {
        let mut conn = self.connection()?;
        let row = conn
            .query_opt(
                "SELECT metadata_json, setup_json FROM games WHERE game_id = $1",
                &[&game_id.to_string()],
            )
            .map_err(|error| storage_error("read game record", error))?;
        row.map(|row| {
            let metadata_json: String = row.get(0);
            let setup_json: String = row.get(1);
            let metadata_dto: GameMetadataDto =
                serde_json::from_str(&metadata_json).map_err(|error| storage_error("deserialize game metadata", error))?;
            let setup_dto: GameSetupDto =
                serde_json::from_str(&setup_json).map_err(|error| storage_error("deserialize game setup", error))?;
            Ok(GameRecord {
                metadata: GameMetadata::try_from(metadata_dto)?,
                setup: setup_dto.into(),
            })
        })
        .transpose()
    }

    fn games_page(&self, page: ListGamesRequest) -> Result<GameListPage, CoreError> {
        let page = ListGamesRequest::new(page.offset, page.limit)?;
        let mut conn = self.connection()?;
        let total: i64 = conn
            .query_one("SELECT COUNT(*) FROM games", &[])
            .map_err(|error| storage_error("count games", error))?
            .get(0);
        let total = to_usize(total, "games count")?;
        let limit = to_usize_i64(page.limit, "games page limit")?;
        let offset = to_usize_i64(page.offset, "games page offset")?;
        let rows = conn
            .query(
                "SELECT metadata_json FROM games ORDER BY created_at DESC, game_id ASC LIMIT $1 OFFSET $2",
                &[&limit, &offset],
            )
            .map_err(|error| storage_error("query games page", error))?;
        let mut games = Vec::with_capacity(rows.len());
        for row in &rows {
            let metadata_json: String = row.get(0);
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

impl GameTimeline for PostgresStore {
    fn append(&self, game_id: GameId, event: NewHistoryEvent) -> Result<HistoryEvent, CoreError> {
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

        let mut conn = self.connection()?;
        let mut tx = conn
            .transaction()
            .map_err(|error| storage_error("begin timeline append", error))?;
        let game_id_text = game_id.to_string();
        tx.execute("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)", &[&game_id_text])
            .map_err(|error| storage_error("lock timeline game", error))?;
        let seq: i64 = tx
            .query_one(
                "SELECT COALESCE(MAX(seq), 0)::bigint + 1 FROM timeline_events WHERE game_id = $1",
                &[&game_id_text],
            )
            .map_err(|error| storage_error("assign timeline seq", error))?
            .get(0);
        tx.execute(
            "INSERT INTO timeline_events (
                game_id, seq, occurred_at, visibility_type, visibility_seat, payload_type, payload_json, thought_id, thought_seat
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            &[
                &game_id_text,
                &seq,
                &format_timestamp(occurred_at),
                &visibility_type,
                &visibility_seat,
                &payload_type,
                &payload_json,
                &thought_id,
                &thought_seat,
            ],
        )
        .map_err(|error| storage_error("insert timeline event", error))?;
        tx.commit().map_err(|error| storage_error("commit timeline append", error))?;

        Ok(HistoryEvent {
            seq: TimelineSeq::from_raw(to_u64(seq, "timeline seq")?),
            occurred_at,
            visibility,
            payload,
        })
    }

    fn history_page(
        &self,
        game_id: GameId,
        page: &HistoryPageRequest,
        role: ViewerRole,
        viewer_seat: Option<SeatId>,
    ) -> Result<HistoryPage, CoreError> {
        let page = HistoryPageRequest::new(page.offset, page.limit)?;
        let (visibility_filter, seat_filter) = visibility_clause(role, viewer_seat)?;
        let game_id_text = game_id.to_string();
        let mut conn = self.connection()?;
        let count_sql = format!("SELECT COUNT(*) FROM timeline_events WHERE game_id = $1{visibility_filter}");
        let total: i64 = match seat_filter {
            Some(seat) => conn.query_one(&count_sql, &[&game_id_text, &seat]),
            None => conn.query_one(&count_sql, &[&game_id_text]),
        }
        .map_err(|error| storage_error("count timeline events", error))?
        .get(0);
        let total = to_usize(total, "timeline event count")?;
        let limit = to_usize_i64(page.limit, "timeline page limit")?;
        let offset = to_usize_i64(page.offset, "timeline page offset")?;
        let raw_rows: Vec<RawTimelineRow> = match seat_filter {
            Some(seat) => {
                let select_sql = format!(
                    "SELECT seq, occurred_at, visibility_type, visibility_seat, payload_json
                     FROM timeline_events WHERE game_id = $1{visibility_filter}
                     ORDER BY seq ASC LIMIT $3 OFFSET $4"
                );
                conn.query(&select_sql, &[&game_id_text, &seat, &limit, &offset])
                    .map(|rows| rows.iter().map(map_timeline_row).collect())
            }
            None => {
                let select_sql = format!(
                    "SELECT seq, occurred_at, visibility_type, visibility_seat, payload_json
                     FROM timeline_events WHERE game_id = $1{visibility_filter}
                     ORDER BY seq ASC LIMIT $2 OFFSET $3"
                );
                conn.query(&select_sql, &[&game_id_text, &limit, &offset])
                    .map(|rows| rows.iter().map(map_timeline_row).collect())
            }
        }
        .map_err(|error| storage_error("query timeline page", error))?;
        let events = raw_rows
            .into_iter()
            .map(raw_to_history_event)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(HistoryPage {
            events,
            total,
            next_offset: next_offset(total, page.offset, page.limit),
        })
    }

    fn latest_thought_id(&self, scope: SeatScope) -> Result<Option<ThoughtId>, CoreError> {
        let mut conn = self.connection()?;
        let max_id: Option<i64> = conn
            .query_one(
                "SELECT MAX(thought_id)::bigint FROM timeline_events
                 WHERE game_id = $1 AND payload_type = 'thought' AND thought_seat = $2",
                &[
                    &scope.game_id.to_string(),
                    &to_usize_i64(scope.seat.index(), "thought scope seat")?,
                ],
            )
            .map_err(|error| storage_error("read latest thought id", error))?
            .get(0);
        max_id
            .map(|id| to_u64(id, "latest thought id").map(ThoughtId::from_raw))
            .transpose()
    }

    fn thoughts_page(&self, scope: SeatScope, page: &ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        let page = ThoughtPageRequest::new(page.after, page.limit)?;
        let after = page.after.map(|id| to_i64(id.raw(), "thought cursor")).transpose()?;
        let limit = to_usize_i64(page.limit, "thought page limit")?
            .checked_add(1)
            .ok_or_else(|| storage_error("thought page", "limit overflow"))?;
        let mut conn = self.connection()?;
        let rows = conn
            .query(
                "SELECT payload_json FROM timeline_events
                 WHERE game_id = $1 AND payload_type = 'thought' AND thought_seat = $2
                   AND ($3::bigint IS NULL OR thought_id > $3)
                 ORDER BY thought_id ASC LIMIT $4",
                &[
                    &scope.game_id.to_string(),
                    &to_usize_i64(scope.seat.index(), "thought scope seat")?,
                    &after,
                    &limit,
                ],
            )
            .map_err(|error| storage_error("query thoughts page", error))?;
        let has_more = rows.len() > page.limit;
        let thoughts = rows
            .iter()
            .take(page.limit)
            .map(|row| decode_thought_payload(scope.game_id, row.get::<_, String>(0).as_str()))
            .collect::<Result<Vec<_>, _>>()?;
        let next = if has_more {
            thoughts.last().map(|thought| thought.thought_id)
        } else {
            None
        };
        Ok(ThoughtPage { thoughts, next })
    }

    fn remove_events_after(&self, game_id: GameId, cutoff: chrono::DateTime<Utc>) -> Result<usize, CoreError> {
        let mut conn = self.connection()?;
        let cutoff = format_timestamp(cutoff);
        let game_id_text = game_id.to_string();
        let events = conn
            .execute(
                "DELETE FROM timeline_events WHERE game_id = $1 AND occurred_at > $2",
                &[&game_id_text, &cutoff],
            )
            .map_err(|error| storage_error("remove timeline events after cutoff", error))?;
        let thoughts = conn
            .execute(
                "DELETE FROM thoughts WHERE game_id = $1 AND created_at > $2",
                &[&game_id_text, &cutoff],
            )
            .map_err(|error| storage_error("remove thoughts after cutoff", error))?;
        usize::try_from(events + thoughts).map_err(|error| storage_error("removed row count", error))
    }
}

impl MessageStore for PostgresStore {
    fn append_message(&self, message: &GameMessage) -> Result<(), CoreError> {
        let mut conn = self.connection()?;
        conn.execute(
            "INSERT INTO messages (game_id, message_id, seat, player_name, text, round, turn, phase, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            &[
                &message.game_id.to_string(),
                &to_i64(message.message_id.raw(), "message id")?,
                &to_usize_i64(message.seat.index(), "message seat")?,
                &message.player_name,
                &message.text,
                &i64::from(message.round),
                &i64::from(message.turn),
                &message.phase,
                &format_timestamp(message.created_at),
            ],
        )
        .map_err(|error| storage_error("append message", error))?;
        Ok(())
    }

    fn messages_for_game(&self, game_id: GameId) -> Result<Vec<GameMessage>, CoreError> {
        let mut conn = self.connection()?;
        let rows = conn
            .query(
                "SELECT message_id, game_id, seat, player_name, text, round, turn, phase, created_at
                 FROM messages WHERE game_id = $1 ORDER BY message_id ASC",
                &[&game_id.to_string()],
            )
            .map_err(|error| storage_error("query game messages", error))?;
        rows.iter().map(map_message_row).map(raw_to_message).collect()
    }

    fn message_page(&self, game_id: GameId, page: MessagePageRequest) -> Result<MessagePage, CoreError> {
        let page = MessagePageRequest::new(page.after, page.limit)?;
        let after = page.after.map(|id| to_i64(id.raw(), "message cursor")).transpose()?;
        let limit = to_usize_i64(page.limit, "message page limit")?
            .checked_add(1)
            .ok_or_else(|| storage_error("message page", "limit overflow"))?;
        let mut conn = self.connection()?;
        let rows = conn
            .query(
                "SELECT message_id, game_id, seat, player_name, text, round, turn, phase, created_at
                 FROM messages WHERE game_id = $1 AND ($2::bigint IS NULL OR message_id > $2)
                 ORDER BY message_id ASC LIMIT $3",
                &[&game_id.to_string(), &after, &limit],
            )
            .map_err(|error| storage_error("query message page", error))?;
        let mut messages = rows
            .iter()
            .map(map_message_row)
            .map(raw_to_message)
            .collect::<Result<Vec<_>, _>>()?;
        let has_more = messages.len() > page.limit;
        messages.truncate(page.limit);
        let next = if has_more {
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
}

impl ThoughtStore for PostgresStore {
    fn append_thought(&self, thought: &Thought) -> Result<(), CoreError> {
        let mut conn = self.connection()?;
        conn.execute(
            "INSERT INTO thoughts (game_id, seat, thought_id, text, created_at) VALUES ($1, $2, $3, $4, $5)",
            &[
                &thought.game_id.to_string(),
                &to_usize_i64(thought.seat.index(), "thought seat")?,
                &to_i64(thought.thought_id.raw(), "thought id")?,
                &thought.text,
                &format_timestamp(thought.created_at),
            ],
        )
        .map_err(|error| storage_error("append thought", error))?;
        Ok(())
    }

    fn thought_page(&self, scope: SeatScope, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        let page = ThoughtPageRequest::new(page.after, page.limit)?;
        let after = page.after.map(|id| to_i64(id.raw(), "thought cursor")).transpose()?;
        let limit = to_usize_i64(page.limit, "thought page limit")?
            .checked_add(1)
            .ok_or_else(|| storage_error("thought page", "limit overflow"))?;
        let mut conn = self.connection()?;
        let rows = conn
            .query(
                "SELECT game_id, seat, thought_id, text, created_at
                 FROM thoughts WHERE game_id = $1 AND seat = $2 AND ($3::bigint IS NULL OR thought_id > $3)
                 ORDER BY thought_id ASC LIMIT $4",
                &[
                    &scope.game_id.to_string(),
                    &to_usize_i64(scope.seat.index(), "thought scope seat")?,
                    &after,
                    &limit,
                ],
            )
            .map_err(|error| storage_error("query thought page", error))?;
        let mut thoughts = rows
            .iter()
            .map(map_thought_row)
            .map(raw_to_thought)
            .collect::<Result<Vec<_>, _>>()?;
        let has_more = thoughts.len() > page.limit;
        thoughts.truncate(page.limit);
        let next = if has_more {
            thoughts.last().map(|thought| thought.thought_id)
        } else {
            None
        };
        Ok(ThoughtPage { thoughts, next })
    }
}
