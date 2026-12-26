use std::{path::Path, sync::Arc};

use agent_knights_core::{
    CachedMessageAudio, CommittedGameAction, CoreError, GameId, GameListPage, GameMessage, GameMetadata, GameRecord, GameSetup,
    GameStore, GameTimeline, HistoryEvent, HistoryPage, HistoryPageRequest, HistoryPayload, ListGamesRequest, MessageAudioStore,
    MessagePage, MessagePageRequest, MessageStore, NewHistoryEvent, PriorityPromptPolicy, SeatId, SeatScope, SimulatorRevision,
    Thought, ThoughtId, ThoughtPage, ThoughtPageRequest, ThoughtRecordOutcome, ThoughtStore, TimelineSeq, ViewerRole,
    pagination::next_offset,
};
use async_trait::async_trait;
use chrono::Utc;
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};

use crate::{
    common::{
        RawGameActionRow, RawMessageRow, RawThoughtRow, RawTimelineRow, VisibilityScope, decode_thought_payload,
        format_timestamp, parse_timestamp, raw_to_game_action, raw_to_history_event, raw_to_message, raw_to_thought, to_i64,
        to_u64, to_usize, to_usize_i64, visibility_columns, visibility_scope,
    },
    dto::{GameActionPayloadDto, GameMetadataDto, GameSetupDto, HistoryPayloadDto},
    error::storage_error,
    schema::apply_migrations,
};

struct SqliteInner {
    conn: Mutex<Connection>,
}

pub struct SqliteStore {
    inner: Arc<SqliteInner>,
}

impl SqliteStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        let conn = Connection::open(path).map_err(|error| storage_error("open sqlite store", error))?;
        Self::from_connection(conn)
    }

    pub fn open_in_memory() -> Result<Self, CoreError> {
        let conn = Connection::open_in_memory().map_err(|error| storage_error("open in-memory sqlite store", error))?;
        Self::from_connection(conn)
    }

    fn from_connection(mut conn: Connection) -> Result<Self, CoreError> {
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|error| storage_error("set sqlite busy timeout", error))?;
        apply_migrations(&mut conn)?;
        Ok(Self {
            inner: Arc::new(SqliteInner { conn: Mutex::new(conn) }),
        })
    }

    async fn run<T, F>(&self, f: F) -> Result<T, CoreError>
    where
        T: Send + 'static,
        F: FnOnce(&SqliteInner) -> Result<T, CoreError> + Send + 'static,
    {
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || f(&inner))
            .await
            .map_err(|error| storage_error("sqlite worker", error))?
    }
}

fn visibility_clause(role: ViewerRole, viewer_seat: Option<SeatId>) -> Result<(&'static str, Option<i64>), CoreError> {
    Ok(match visibility_scope(role, viewer_seat) {
        VisibilityScope::Public => (" AND visibility_type = 'public'", None),
        VisibilityScope::Seat(seat) => (
            " AND (visibility_type = 'public' OR (visibility_type = 'seat' AND visibility_seat = ?2))",
            Some(to_usize_i64(seat.index(), "viewer seat")?),
        ),
        VisibilityScope::Full => ("", None),
    })
}

fn map_timeline_row(row: &Row<'_>) -> rusqlite::Result<RawTimelineRow> {
    Ok(RawTimelineRow {
        seq: row.get(0)?,
        occurred_at: row.get(1)?,
        visibility_type: row.get(2)?,
        visibility_seat: row.get(3)?,
        payload_json: row.get(4)?,
    })
}

impl SqliteInner {
    fn save_game(&self, record: &GameRecord) -> Result<(), CoreError> {
        let metadata_json = serde_json::to_string(&GameMetadataDto::from(&record.metadata))
            .map_err(|error| storage_error("serialize game metadata", error))?;
        let setup_json = serde_json::to_string(&GameSetupDto::from(&record.setup))
            .map_err(|error| storage_error("serialize game setup", error))?;
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO games (game_id, created_at, metadata_json, setup_json) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(game_id) DO UPDATE SET
                 created_at = excluded.created_at,
                 metadata_json = excluded.metadata_json,
                 setup_json = excluded.setup_json",
            params![
                record.metadata.game_id.to_string(),
                format_timestamp(record.metadata.created_at),
                metadata_json,
                setup_json,
            ],
        )
        .map_err(|error| storage_error("save game record", error))?;
        Ok(())
    }

    fn update_game_metadata(&self, metadata: &GameMetadata) -> Result<(), CoreError> {
        let metadata_json = serde_json::to_string(&GameMetadataDto::from(metadata))
            .map_err(|error| storage_error("serialize game metadata", error))?;
        let conn = self.conn.lock();
        let changed = conn
            .execute(
                "UPDATE games SET metadata_json = ?1 WHERE game_id = ?2",
                params![metadata_json, metadata.game_id.to_string()],
            )
            .map_err(|error| storage_error("update game metadata", error))?;
        if changed == 0 {
            return Err(CoreError::GameNotFound(metadata.game_id));
        }
        Ok(())
    }

    fn update_game_setup(&self, game_id: GameId, setup: &GameSetup) -> Result<(), CoreError> {
        let setup_json =
            serde_json::to_string(&GameSetupDto::from(setup)).map_err(|error| storage_error("serialize game setup", error))?;
        let conn = self.conn.lock();
        let changed = conn
            .execute(
                "UPDATE games SET setup_json = ?1 WHERE game_id = ?2",
                params![setup_json, game_id.to_string()],
            )
            .map_err(|error| storage_error("update game setup", error))?;
        if changed == 0 {
            return Err(CoreError::GameNotFound(game_id));
        }
        Ok(())
    }

    fn append_game_action(&self, action: &CommittedGameAction) -> Result<(), CoreError> {
        let payload_json = serde_json::to_string(&GameActionPayloadDto::from(&action.payload))
            .map_err(|error| storage_error("serialize game action payload", error))?;
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO game_actions (game_id, action_id, seat, payload_json, committed_at, simulator_revision, priority_prompt_policy) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                action.game_id.to_string(),
                action.action_id.to_string(),
                to_usize_i64(action.seat.index(), "game action seat")?,
                payload_json,
                format_timestamp(action.committed_at),
                action.simulator_revision.map(SimulatorRevision::label),
                action.priority_prompt_policy.map(PriorityPromptPolicy::label),
            ],
        )
        .map_err(|error| storage_error("append game action", error))?;
        Ok(())
    }

    fn game_actions(&self, game_id: GameId) -> Result<Vec<CommittedGameAction>, CoreError> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT game_id, action_id, seat, payload_json, committed_at, simulator_revision, priority_prompt_policy
                 FROM game_actions WHERE game_id = ?1 ORDER BY seq ASC",
            )
            .map_err(|error| storage_error("prepare game actions query", error))?;
        let rows = stmt
            .query_map(params![game_id.to_string()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                ))
            })
            .map_err(|error| storage_error("query game actions", error))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|error| storage_error("read game action rows", error))?;
        rows.into_iter()
            .enumerate()
            .map(
                |(index, (game_id, action_id, seat, payload_json, committed_at, simulator_revision, priority_prompt_policy))| {
                    raw_to_game_action(
                        index,
                        RawGameActionRow {
                            game_id,
                            action_id,
                            seat,
                            payload_json,
                            committed_at,
                            simulator_revision,
                            priority_prompt_policy,
                        },
                    )
                },
            )
            .collect()
    }

    fn remove_game_action(&self, game_id: GameId, action_id: agent_knights_core::GameActionId) -> Result<(), CoreError> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM game_actions WHERE game_id = ?1 AND action_id = ?2",
            params![game_id.to_string(), action_id.to_string()],
        )
        .map_err(|error| storage_error("remove game action", error))?;
        Ok(())
    }

    fn game_record(&self, game_id: GameId) -> Result<Option<GameRecord>, CoreError> {
        let row: Option<(String, String)> = self
            .conn
            .lock()
            .query_row(
                "SELECT metadata_json, setup_json FROM games WHERE game_id = ?1",
                params![game_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|error| storage_error("read game record", error))?;
        row.map(|(metadata_json, setup_json)| {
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

    fn games_page(&self, page: ListGamesRequest) -> Result<GameListPage, CoreError> {
        let page = ListGamesRequest::new(page.offset, page.limit)?;
        let conn = self.conn.lock();
        let total: i64 = conn
            .query_row("SELECT COUNT(*) FROM games", [], |row| row.get(0))
            .map_err(|error| storage_error("count games", error))?;
        let total = to_usize(total, "games count")?;
        let limit = to_usize_i64(page.limit, "games page limit")?;
        let offset = to_usize_i64(page.offset, "games page offset")?;
        let mut stmt = conn
            .prepare("SELECT metadata_json FROM games ORDER BY created_at DESC, game_id ASC LIMIT ?1 OFFSET ?2")
            .map_err(|error| storage_error("prepare games page query", error))?;
        let rows = stmt
            .query_map(params![limit, offset], |row| row.get::<_, String>(0))
            .map_err(|error| storage_error("query games page", error))?;
        let mut games = Vec::new();
        for metadata_json in rows {
            let metadata_json = metadata_json.map_err(|error| storage_error("read games page row", error))?;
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

fn append_timeline_events_in_tx(
    tx: &rusqlite::Transaction<'_>,
    game_id_text: &str,
    events: Vec<NewHistoryEvent>,
) -> Result<Vec<HistoryEvent>, CoreError> {
    let last_seq: Option<i64> = tx
        .query_row(
            "SELECT last_seq FROM timeline_sequences WHERE game_id = ?1",
            params![game_id_text],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| storage_error("read timeline seq", error))?;
    let count = i64::try_from(events.len()).map_err(|error| storage_error("timeline batch size", error))?;
    let first_seq = last_seq
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| storage_error("assign timeline seq", "sequence overflow"))?;
    let final_seq = first_seq
        .checked_add(count - 1)
        .ok_or_else(|| storage_error("assign timeline seq", "sequence overflow"))?;
    tx.execute(
        "INSERT INTO timeline_sequences (game_id, last_seq) VALUES (?1, ?2)
         ON CONFLICT(game_id) DO UPDATE SET last_seq = EXCLUDED.last_seq",
        params![game_id_text, final_seq],
    )
    .map_err(|error| storage_error("assign timeline seq", error))?;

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
        tx.execute(
            "INSERT INTO timeline_events (
                game_id, seq, occurred_at, visibility_type, visibility_seat, payload_type, payload_json, thought_id, thought_seat
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                game_id_text,
                seq,
                format_timestamp(occurred_at),
                visibility_type,
                visibility_seat,
                payload_type,
                payload_json,
                thought_id,
                thought_seat,
            ],
        )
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

impl SqliteInner {
    fn append(&self, game_id: GameId, event: NewHistoryEvent) -> Result<HistoryEvent, CoreError> {
        let mut stored = self.append_many(game_id, vec![event])?;
        stored
            .pop()
            .ok_or_else(|| storage_error("append timeline event", "empty append result"))
    }

    fn append_many(&self, game_id: GameId, events: Vec<NewHistoryEvent>) -> Result<Vec<HistoryEvent>, CoreError> {
        if events.is_empty() {
            return Ok(Vec::new());
        }
        let game_id_text = game_id.to_string();
        let mut conn = self.conn.lock();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| storage_error("begin timeline append", error))?;
        let stored = append_timeline_events_in_tx(&tx, &game_id_text, events)?;
        tx.commit().map_err(|error| storage_error("commit timeline append", error))?;
        Ok(stored)
    }

    fn record_thought(&self, thought: &Thought) -> Result<(), CoreError> {
        let game_id = thought.game_id;
        let game_id_text = game_id.to_string();
        let mut conn = self.conn.lock();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| storage_error("begin thought record", error))?;
        tx.execute(
            "INSERT INTO thoughts (game_id, seat, thought_id, text, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                game_id_text,
                to_usize_i64(thought.seat.index(), "thought seat")?,
                to_i64(thought.thought_id.raw(), "thought id")?,
                thought.text,
                format_timestamp(thought.created_at),
            ],
        )
        .map_err(|error| storage_error("append thought", error))?;
        append_timeline_events_in_tx(&tx, &game_id_text, vec![thought.timeline_event()])?;
        tx.commit().map_err(|error| storage_error("commit thought record", error))?;
        Ok(())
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
        let conn = self.conn.lock();
        let game_id_text = game_id.to_string();
        let count_sql = format!("SELECT COUNT(*) FROM timeline_events WHERE game_id = ?1{visibility_filter}");
        let total: i64 = match seat_filter {
            Some(seat) => conn.query_row(&count_sql, params![&game_id_text, seat], |row| row.get(0)),
            None => conn.query_row(&count_sql, params![&game_id_text], |row| row.get(0)),
        }
        .map_err(|error| storage_error("count timeline events", error))?;
        let total = to_usize(total, "timeline event count")?;
        let limit = to_usize_i64(page.limit, "timeline page limit")?;
        let offset = to_usize_i64(page.offset, "timeline page offset")?;
        let select_sql = match seat_filter {
            Some(_) => format!(
                "SELECT seq, occurred_at, visibility_type, visibility_seat, payload_json
                 FROM timeline_events WHERE game_id = ?1{visibility_filter}
                 ORDER BY seq ASC LIMIT ?3 OFFSET ?4"
            ),
            None => format!(
                "SELECT seq, occurred_at, visibility_type, visibility_seat, payload_json
                 FROM timeline_events WHERE game_id = ?1{visibility_filter}
                 ORDER BY seq ASC LIMIT ?2 OFFSET ?3"
            ),
        };
        let mut stmt = conn
            .prepare(&select_sql)
            .map_err(|error| storage_error("prepare timeline page query", error))?;
        let raw_rows: Vec<RawTimelineRow> = match seat_filter {
            Some(seat) => stmt
                .query_map(params![&game_id_text, seat, limit, offset], map_timeline_row)
                .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
                .map_err(|error| storage_error("query timeline page", error))?,
            None => stmt
                .query_map(params![&game_id_text, limit, offset], map_timeline_row)
                .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
                .map_err(|error| storage_error("query timeline page", error))?,
        };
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
        let conn = self.conn.lock();
        let max_id: Option<i64> = conn
            .query_row(
                "SELECT MAX(thought_id) FROM timeline_events
                 WHERE game_id = ?1 AND payload_type = 'thought' AND thought_seat = ?2",
                params![
                    scope.game_id.to_string(),
                    to_usize_i64(scope.seat.index(), "thought scope seat")?,
                ],
                |row| row.get(0),
            )
            .map_err(|error| storage_error("read latest thought id", error))?;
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
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT payload_json FROM timeline_events
                 WHERE game_id = ?1 AND payload_type = 'thought' AND thought_seat = ?2
                   AND (?3 IS NULL OR thought_id > ?3)
                 ORDER BY thought_id ASC LIMIT ?4",
            )
            .map_err(|error| storage_error("prepare thoughts page query", error))?;
        let payloads = stmt
            .query_map(
                params![
                    scope.game_id.to_string(),
                    to_usize_i64(scope.seat.index(), "thought scope seat")?,
                    after,
                    limit,
                ],
                |row| row.get::<_, String>(0),
            )
            .map_err(|error| storage_error("query thoughts page", error))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|error| storage_error("read thoughts page rows", error))?;
        let has_more = payloads.len() > page.limit;
        let thoughts = payloads
            .iter()
            .take(page.limit)
            .map(|payload_json| decode_thought_payload(scope.game_id, payload_json))
            .collect::<Result<Vec<_>, _>>()?;
        let next = if has_more {
            thoughts.last().map(|thought| thought.thought_id)
        } else {
            None
        };
        Ok(ThoughtPage { thoughts, next })
    }

    fn latest_thoughts(&self, scope: SeatScope, limit: usize) -> Result<Vec<Thought>, CoreError> {
        let limit = to_usize_i64(limit, "thought history limit")?;
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT payload_json FROM timeline_events
                 WHERE game_id = ?1 AND payload_type = 'thought' AND thought_seat = ?2
                 ORDER BY thought_id DESC LIMIT ?3",
            )
            .map_err(|error| storage_error("prepare latest thoughts query", error))?;
        let payloads = stmt
            .query_map(
                params![
                    scope.game_id.to_string(),
                    to_usize_i64(scope.seat.index(), "thought scope seat")?,
                    limit,
                ],
                |row| row.get::<_, String>(0),
            )
            .map_err(|error| storage_error("query latest thoughts", error))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|error| storage_error("read latest thought rows", error))?;
        let mut thoughts = payloads
            .iter()
            .map(|payload_json| decode_thought_payload(scope.game_id, payload_json))
            .collect::<Result<Vec<_>, _>>()?;
        thoughts.reverse();
        Ok(thoughts)
    }

    fn remove_events_after(&self, game_id: GameId, cutoff: chrono::DateTime<Utc>) -> Result<usize, CoreError> {
        let mut conn = self.conn.lock();
        let cutoff = format_timestamp(cutoff);
        let game_id_text = game_id.to_string();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| storage_error("begin remove events", error))?;
        let events = tx
            .execute(
                "DELETE FROM timeline_events WHERE game_id = ?1 AND occurred_at > ?2",
                params![&game_id_text, &cutoff],
            )
            .map_err(|error| storage_error("remove timeline events after cutoff", error))?;
        let thoughts = tx
            .execute(
                "DELETE FROM thoughts WHERE game_id = ?1 AND created_at > ?2",
                params![&game_id_text, &cutoff],
            )
            .map_err(|error| storage_error("remove thoughts after cutoff", error))?;
        tx.commit().map_err(|error| storage_error("commit remove events", error))?;
        Ok(events + thoughts)
    }
}

fn map_message_row(row: &Row<'_>) -> rusqlite::Result<RawMessageRow> {
    Ok(RawMessageRow {
        message_id: row.get(0)?,
        game_id: row.get(1)?,
        seat: row.get(2)?,
        player_name: row.get(3)?,
        text: row.get(4)?,
        round: row.get(5)?,
        turn: row.get(6)?,
        phase: row.get(7)?,
        created_at: row.get(8)?,
    })
}

impl SqliteInner {
    fn append_message(&self, message: &GameMessage) -> Result<(), CoreError> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO messages (game_id, message_id, seat, player_name, text, round, turn, phase, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                message.game_id.to_string(),
                to_i64(message.message_id.raw(), "message id")?,
                to_usize_i64(message.seat.index(), "message seat")?,
                message.player_name,
                message.text,
                i64::from(message.round),
                i64::from(message.turn),
                message.phase,
                format_timestamp(message.created_at),
            ],
        )
        .map_err(|error| storage_error("append message", error))?;
        Ok(())
    }

    fn messages_for_game(&self, game_id: GameId) -> Result<Vec<GameMessage>, CoreError> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT message_id, game_id, seat, player_name, text, round, turn, phase, created_at
                 FROM messages WHERE game_id = ?1 ORDER BY message_id ASC",
            )
            .map_err(|error| storage_error("prepare game messages query", error))?;
        let raw_rows: Vec<RawMessageRow> = stmt
            .query_map(params![game_id.to_string()], map_message_row)
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(|error| storage_error("query game messages", error))?;
        raw_rows.into_iter().map(raw_to_message).collect()
    }

    fn message_page(&self, game_id: GameId, page: MessagePageRequest) -> Result<MessagePage, CoreError> {
        let page = page.validated()?;
        match page {
            MessagePageRequest::After { after, limit } => {
                let after = after.map(|id| to_i64(id.raw(), "message cursor")).transpose()?;
                let query_limit = to_usize_i64(limit, "message page limit")?
                    .checked_add(1)
                    .ok_or_else(|| storage_error("message page", "limit overflow"))?;
                let conn = self.conn.lock();
                let mut stmt = conn
                    .prepare(
                        "SELECT message_id, game_id, seat, player_name, text, round, turn, phase, created_at
                         FROM messages WHERE game_id = ?1 AND (?2 IS NULL OR message_id > ?2)
                         ORDER BY message_id ASC LIMIT ?3",
                    )
                    .map_err(|error| storage_error("prepare message page query", error))?;
                let raw_rows: Vec<RawMessageRow> = stmt
                    .query_map(params![game_id.to_string(), after, query_limit], map_message_row)
                    .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
                    .map_err(|error| storage_error("query message page", error))?;
                let mut messages = raw_rows.into_iter().map(raw_to_message).collect::<Result<Vec<_>, _>>()?;
                let has_more = messages.len() > limit;
                messages.truncate(limit);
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
            MessagePageRequest::Latest { limit } => {
                let limit = to_usize_i64(limit, "message page limit")?;
                let conn = self.conn.lock();
                let mut stmt = conn
                    .prepare(
                        "SELECT message_id, game_id, seat, player_name, text, round, turn, phase, created_at
                         FROM messages WHERE game_id = ?1 ORDER BY message_id DESC LIMIT ?2",
                    )
                    .map_err(|error| storage_error("prepare latest message page query", error))?;
                let raw_rows: Vec<RawMessageRow> = stmt
                    .query_map(params![game_id.to_string(), limit], map_message_row)
                    .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
                    .map_err(|error| storage_error("query latest message page", error))?;
                let mut messages = raw_rows.into_iter().map(raw_to_message).collect::<Result<Vec<_>, _>>()?;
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

fn map_thought_row(row: &Row<'_>) -> rusqlite::Result<RawThoughtRow> {
    Ok(RawThoughtRow {
        game_id: row.get(0)?,
        seat: row.get(1)?,
        thought_id: row.get(2)?,
        text: row.get(3)?,
        created_at: row.get(4)?,
    })
}

impl SqliteInner {
    fn append_thought(&self, thought: &Thought) -> Result<(), CoreError> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO thoughts (game_id, seat, thought_id, text, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                thought.game_id.to_string(),
                to_usize_i64(thought.seat.index(), "thought seat")?,
                to_i64(thought.thought_id.raw(), "thought id")?,
                thought.text,
                format_timestamp(thought.created_at),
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
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT game_id, seat, thought_id, text, created_at
                 FROM thoughts WHERE game_id = ?1 AND seat = ?2 AND (?3 IS NULL OR thought_id > ?3)
                 ORDER BY thought_id ASC LIMIT ?4",
            )
            .map_err(|error| storage_error("prepare thought page query", error))?;
        let raw_rows: Vec<RawThoughtRow> = stmt
            .query_map(
                params![
                    scope.game_id.to_string(),
                    to_usize_i64(scope.seat.index(), "thought scope seat")?,
                    after,
                    limit,
                ],
                map_thought_row,
            )
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(|error| storage_error("query thought page", error))?;
        let mut thoughts = raw_rows.into_iter().map(raw_to_thought).collect::<Result<Vec<_>, _>>()?;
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

#[async_trait]
impl GameStore for SqliteStore {
    async fn save_game(&self, record: &GameRecord) -> Result<(), CoreError> {
        let record = record.clone();
        self.run(move |inner| inner.save_game(&record)).await
    }

    async fn update_game_metadata(&self, metadata: &GameMetadata) -> Result<(), CoreError> {
        let metadata = metadata.clone();
        self.run(move |inner| inner.update_game_metadata(&metadata)).await
    }

    async fn update_game_setup(&self, game_id: GameId, setup: &GameSetup) -> Result<(), CoreError> {
        let setup = setup.clone();
        self.run(move |inner| inner.update_game_setup(game_id, &setup)).await
    }

    async fn append_game_action(&self, action: &CommittedGameAction) -> Result<(), CoreError> {
        let action = action.clone();
        self.run(move |inner| inner.append_game_action(&action)).await
    }

    async fn game_actions(&self, game_id: GameId) -> Result<Vec<CommittedGameAction>, CoreError> {
        self.run(move |inner| inner.game_actions(game_id)).await
    }

    async fn remove_game_action(&self, game_id: GameId, action_id: agent_knights_core::GameActionId) -> Result<(), CoreError> {
        self.run(move |inner| inner.remove_game_action(game_id, action_id)).await
    }

    async fn game_record(&self, game_id: GameId) -> Result<Option<GameRecord>, CoreError> {
        self.run(move |inner| inner.game_record(game_id)).await
    }

    async fn games_page(&self, page: ListGamesRequest) -> Result<GameListPage, CoreError> {
        self.run(move |inner| inner.games_page(page)).await
    }
}

#[async_trait]
impl GameTimeline for SqliteStore {
    async fn append(&self, game_id: GameId, event: NewHistoryEvent) -> Result<HistoryEvent, CoreError> {
        self.run(move |inner| inner.append(game_id, event)).await
    }

    async fn append_many(&self, game_id: GameId, events: Vec<NewHistoryEvent>) -> Result<Vec<HistoryEvent>, CoreError> {
        self.run(move |inner| inner.append_many(game_id, events)).await
    }

    async fn history_page(
        &self,
        game_id: GameId,
        page: &HistoryPageRequest,
        role: ViewerRole,
        viewer_seat: Option<SeatId>,
    ) -> Result<HistoryPage, CoreError> {
        let page = *page;
        self.run(move |inner| inner.history_page(game_id, &page, role, viewer_seat))
            .await
    }

    async fn thoughts_page(&self, scope: SeatScope, page: &ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        let page = *page;
        self.run(move |inner| inner.thoughts_page(scope, &page)).await
    }

    async fn latest_thoughts(&self, scope: SeatScope, limit: usize) -> Result<Vec<Thought>, CoreError> {
        self.run(move |inner| inner.latest_thoughts(scope, limit)).await
    }

    async fn latest_thought_id(&self, scope: SeatScope) -> Result<Option<ThoughtId>, CoreError> {
        self.run(move |inner| inner.latest_thought_id(scope)).await
    }

    async fn remove_events_after(&self, game_id: GameId, cutoff: chrono::DateTime<Utc>) -> Result<usize, CoreError> {
        self.run(move |inner| inner.remove_events_after(game_id, cutoff)).await
    }
}

#[async_trait]
impl MessageStore for SqliteStore {
    async fn append_message(&self, message: &GameMessage) -> Result<(), CoreError> {
        let message = message.clone();
        self.run(move |inner| inner.append_message(&message)).await
    }

    async fn messages_for_game(&self, game_id: GameId) -> Result<Vec<GameMessage>, CoreError> {
        self.run(move |inner| inner.messages_for_game(game_id)).await
    }

    async fn message_page(&self, game_id: GameId, page: MessagePageRequest) -> Result<MessagePage, CoreError> {
        self.run(move |inner| inner.message_page(game_id, page)).await
    }
}

#[async_trait]
impl ThoughtStore for SqliteStore {
    async fn append_thought(&self, thought: &Thought) -> Result<(), CoreError> {
        let thought = thought.clone();
        self.run(move |inner| inner.append_thought(&thought)).await
    }

    async fn record_thought(&self, thought: &Thought) -> Result<ThoughtRecordOutcome, CoreError> {
        let thought = thought.clone();
        self.run(move |inner| inner.record_thought(&thought)).await?;
        Ok(ThoughtRecordOutcome::Recorded)
    }

    async fn thought_page(&self, scope: SeatScope, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        self.run(move |inner| inner.thought_page(scope, page)).await
    }
}

impl SqliteInner {
    fn message_audio(&self, cache_key: &str) -> Result<Option<CachedMessageAudio>, CoreError> {
        let conn = self.conn.lock();
        let raw: Option<(String, String, Vec<u8>, String)> = conn
            .query_row(
                "SELECT cache_key, content_type, bytes, created_at FROM message_audio WHERE cache_key = ?1",
                params![cache_key],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|error| storage_error("load message audio", error))?;
        let Some((cache_key, content_type, bytes, created_at)) = raw else {
            return Ok(None);
        };
        Ok(Some(CachedMessageAudio {
            cache_key,
            content_type,
            bytes,
            created_at: parse_timestamp(&created_at, "message audio created_at")?,
        }))
    }

    fn store_message_audio(&self, audio: &CachedMessageAudio) -> Result<(), CoreError> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO message_audio (cache_key, content_type, bytes, created_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(cache_key) DO UPDATE SET
                 content_type = excluded.content_type,
                 bytes = excluded.bytes,
                 created_at = excluded.created_at",
            params![audio.cache_key, audio.content_type, audio.bytes, format_timestamp(audio.created_at)],
        )
        .map_err(|error| storage_error("store message audio", error))?;
        Ok(())
    }
}

#[async_trait]
impl MessageAudioStore for SqliteStore {
    async fn message_audio(&self, cache_key: &str) -> Result<Option<CachedMessageAudio>, CoreError> {
        let cache_key = cache_key.to_owned();
        self.run(move |inner| inner.message_audio(&cache_key)).await
    }

    async fn store_message_audio(&self, audio: &CachedMessageAudio) -> Result<(), CoreError> {
        let audio = audio.clone();
        self.run(move |inner| inner.store_message_audio(&audio)).await
    }
}
