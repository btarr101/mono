use std::str::FromStr;

use agent_knights_core::{
    CoreError, EventVisibility, GameId, GameMessage, HistoryEvent, HistoryPayload, MessageId, SeatId, Thought, ThoughtId,
    TimelineSeq,
};
use chrono::{DateTime, SecondsFormat, Utc};

use crate::{dto::HistoryPayloadDto, error::storage_error};

pub fn format_timestamp(value: DateTime<Utc>) -> String { value.to_rfc3339_opts(SecondsFormat::Nanos, true) }

pub fn parse_timestamp(value: &str, context: &str) -> Result<DateTime<Utc>, CoreError> {
    DateTime::parse_from_rfc3339(value)
        .map(|parsed| parsed.with_timezone(&Utc))
        .map_err(|error| storage_error(context, error))
}

pub fn to_i64(value: u64, context: &str) -> Result<i64, CoreError> {
    i64::try_from(value).map_err(|error| storage_error(context, error))
}

pub fn to_usize_i64(value: usize, context: &str) -> Result<i64, CoreError> {
    i64::try_from(value).map_err(|error| storage_error(context, error))
}

pub fn to_u64(value: i64, context: &str) -> Result<u64, CoreError> {
    u64::try_from(value).map_err(|error| storage_error(context, error))
}

pub fn to_usize(value: i64, context: &str) -> Result<usize, CoreError> {
    usize::try_from(value).map_err(|error| storage_error(context, error))
}

pub fn visibility_columns(visibility: &EventVisibility) -> Result<(&'static str, Option<i64>), CoreError> {
    Ok(match visibility {
        EventVisibility::Public => ("public", None),
        EventVisibility::Seat(seat) => ("seat", Some(to_usize_i64(seat.index(), "visibility seat")?)),
        EventVisibility::FullOnly => ("full", None),
    })
}

pub struct RawTimelineRow {
    pub seq: i64,
    pub occurred_at: String,
    pub visibility_type: String,
    pub visibility_seat: Option<i64>,
    pub payload_json: String,
}

pub fn raw_to_history_event(row: RawTimelineRow) -> Result<HistoryEvent, CoreError> {
    let visibility = match row.visibility_type.as_str() {
        "public" => EventVisibility::Public,
        "seat" => {
            let seat = row
                .visibility_seat
                .ok_or_else(|| storage_error("timeline event", "seat visibility is missing its seat"))?;
            EventVisibility::Seat(SeatId::from_index(to_usize(seat, "timeline visibility seat")?))
        }
        "full" => EventVisibility::FullOnly,
        other => return Err(storage_error("timeline event", format!("unknown visibility type {other}"))),
    };
    let payload_dto: HistoryPayloadDto =
        serde_json::from_str(&row.payload_json).map_err(|error| storage_error("deserialize timeline payload", error))?;
    Ok(HistoryEvent {
        seq: TimelineSeq::from_raw(to_u64(row.seq, "timeline seq")?),
        occurred_at: parse_timestamp(&row.occurred_at, "timeline occurred_at")?,
        visibility,
        payload: HistoryPayload::from(payload_dto),
    })
}

pub fn decode_thought_payload(game_id: GameId, payload_json: &str) -> Result<Thought, CoreError> {
    let payload_dto: HistoryPayloadDto =
        serde_json::from_str(payload_json).map_err(|error| storage_error("deserialize thought payload", error))?;
    match HistoryPayload::from(payload_dto) {
        HistoryPayload::ThoughtRecorded(recorded) => Ok(Thought {
            thought_id: recorded.thought_id,
            game_id,
            seat: recorded.seat,
            text: recorded.text,
            created_at: recorded.created_at,
        }),
        HistoryPayload::Game(_) => Err(storage_error("decode thought", "timeline payload is not a thought")),
    }
}

pub struct RawMessageRow {
    pub message_id: i64,
    pub game_id: String,
    pub seat: i64,
    pub player_name: String,
    pub text: String,
    pub round: i64,
    pub turn: i64,
    pub phase: Option<String>,
    pub created_at: String,
}

pub fn raw_to_message(row: RawMessageRow) -> Result<GameMessage, CoreError> {
    Ok(GameMessage {
        message_id: MessageId::from_raw(to_u64(row.message_id, "message id")?),
        game_id: GameId::from_str(&row.game_id).map_err(|error| storage_error("parse message game id", error))?,
        seat: SeatId::from_index(to_usize(row.seat, "message seat")?),
        player_name: row.player_name,
        text: row.text,
        round: u32::try_from(row.round).map_err(|error| storage_error("message round", error))?,
        turn: u32::try_from(row.turn).map_err(|error| storage_error("message turn", error))?,
        phase: row.phase,
        created_at: parse_timestamp(&row.created_at, "message created_at")?,
    })
}

pub struct RawThoughtRow {
    pub game_id: String,
    pub seat: i64,
    pub thought_id: i64,
    pub text: String,
    pub created_at: String,
}

pub fn raw_to_thought(row: RawThoughtRow) -> Result<Thought, CoreError> {
    Ok(Thought {
        thought_id: ThoughtId::from_raw(to_u64(row.thought_id, "thought id")?),
        game_id: GameId::from_str(&row.game_id).map_err(|error| storage_error("parse thought game id", error))?,
        seat: SeatId::from_index(to_usize(row.seat, "thought seat")?),
        text: row.text,
        created_at: parse_timestamp(&row.created_at, "thought created_at")?,
    })
}
