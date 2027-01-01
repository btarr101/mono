use agent_knights_core::{
    AttackTargetInput, AttackerInput, BlockerInput, CounterAllocationInput, DistributionInput, GameActionPayload, GameObjectId,
    ManaPaymentAction, ManaPaymentInput, PassUntil, ProliferateInput, SeatId, TargetInput,
};
pub use agent_knights_wire::requests::{CreateGameRequest, TableTalkModeRequest};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer};

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListGamesRequest {
    /// Result offset. Defaults to 0.
    pub offset: Option<usize>,
    /// Maximum games per page (default 50, max 200).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetGameRequest {
    pub game_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportGameRequest {
    pub game_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetCreateStatusRequest {
    pub game_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ResumeGameRequest {
    pub game_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetResumeStatusRequest {
    pub game_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetGameStateRequest {
    /// Optional when token supplies it.
    pub game_id: Option<String>,
    /// Optional seat JWT/short seat handle, spectator, or admin token. Omit for the public view.
    pub token: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetGameHistoryRequest {
    /// Optional when token supplies it.
    pub game_id: Option<String>,
    /// Optional seat JWT/handle, spectator, or admin token. Omit for public history.
    pub token: Option<String>,
    /// Result offset. Defaults to 0.
    pub offset: Option<usize>,
    /// Maximum events per page (default 50, max 200).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetGameMessagesRequest {
    /// Optional when token supplies it.
    pub game_id: Option<String>,
    /// Optional seat JWT/handle, spectator, or admin token. Omit for the public board.
    pub token: Option<String>,
    /// Optional message id cursor; only messages with a greater id are returned.
    pub after: Option<u64>,
    /// Maximum messages per page (default 50, max 200).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetGameActionsRequest {
    /// Optional when seat_token supplies it.
    pub game_id: Option<String>,
    /// Required: the seat JWT or short ak1./ak2. seat handle for this seat.
    pub seat_token: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RecordThoughtRequest {
    /// Required: the seat JWT or short ak1./ak2. seat handle for this seat.
    pub seat_token: String,
    pub text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetThoughtsRequest {
    /// Required: the seat JWT or short ak1./ak2. seat handle for this seat.
    pub seat_token: String,
    /// Optional thought id cursor; only thoughts with a greater id are returned.
    pub after: Option<u64>,
    /// Maximum thoughts per page (default 50, max 200).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SendGameMessageRequest {
    pub game_id: Option<String>,
    /// Required: the seat JWT or short ak1./ak2. seat handle for this seat.
    pub seat_token: String,
    pub text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PassGameMessagePriorityRequest {
    pub game_id: Option<String>,
    /// Required: the seat JWT or short ak1./ak2. seat handle for this seat.
    pub seat_token: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetGameUpdatesRequest {
    pub game_id: Option<String>,
    /// Required: the seat JWT or short ak1./ak2. seat handle for this seat.
    pub seat_token: String,
    /// Optional update cursor from a previous batch; pass the cursor string exactly as returned (legacy bare numbers are also accepted). Omit for the initial bootstrap.
    #[serde(default, deserialize_with = "deserialize_optional_cursor")]
    #[schemars(with = "Option<String>")]
    pub cursor: Option<u64>,
    /// Maximum time to wait for an update in milliseconds (default 30000, max 120000).
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct SearchCardsRequest {
    /// Free-text case-insensitive substring search across card name, oracle text, and type line.
    pub query: Option<String>,
    /// Case-insensitive substring match on the card name (exact name matches rank first when this is the only filter).
    pub name: Option<String>,
    /// Case-insensitive substring match on oracle text (including card faces).
    pub oracle_text: Option<String>,
    /// Case-insensitive substring match on the type line.
    pub type_line: Option<String>,
    /// Only cards whose colors are within these letters (e.g. ["W","U"]; W/U/B/R/G). Colorless counts as within any list.
    pub colors: Option<Vec<String>>,
    /// Only cards whose color identity is within these letters (e.g. ["W","U"]; W/U/B/R/G). Colorless counts as within any list.
    pub color_identity: Option<Vec<String>>,
    /// Minimum mana value, inclusive.
    pub mana_value_min: Option<f64>,
    /// Maximum mana value, inclusive.
    pub mana_value_max: Option<f64>,
    /// Only cards playable in this format (Scryfall legality key, e.g. `commander`, `modern`, `pauper`).
    pub format: Option<String>,
    /// Maximum cards per page (default 20, max 50).
    pub limit: Option<usize>,
    /// Result offset. Defaults to 0.
    pub offset: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SubmitGameActionRequest {
    pub game_id: Option<String>,
    /// Required: the seat JWT or short ak1./ak2. seat handle for this seat.
    pub seat_token: String,
    pub action_id: String,
    /// Kind-appropriate action payload. Priority accepts `{ "action_index": n }` or `{ "kind": "priority", "action_index": n }`.
    pub action: GameActionPayloadRequest,
    /// Required for significant submissions (anything except mana_payment, pass_priority, and mechanical cost steps); recorded in the seat journal.
    pub thought: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum GameActionPayloadRequest {
    PriorityShorthand { action_index: usize },
    Tagged(GameActionPayloadTaggedRequest),
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GameActionPayloadTaggedRequest {
    Priority {
        action_index: usize,
    },
    PassUntil {
        until: PassUntilRequest,
    },
    Boolean {
        value: bool,
    },
    Number {
        value: u32,
    },
    Text {
        text: String,
    },
    Objects {
        object_ids: Vec<u64>,
    },
    Options {
        indices: Vec<usize>,
    },
    Targets {
        targets: Vec<TargetInputRequest>,
    },
    Attackers {
        attackers: Vec<AttackerInputRequest>,
    },
    Blockers {
        blockers: Vec<BlockerInputRequest>,
    },
    Distribution {
        distribution: Vec<DistributionInputRequest>,
    },
    Colors {
        colors: Vec<String>,
    },
    Counters {
        counters: Vec<CounterAllocationRequest>,
    },
    Partition {
        object_ids: Vec<u64>,
    },
    Proliferate {
        permanents: Vec<u64>,
        players: Vec<usize>,
    },
    ManaPayment {
        action: ManaPaymentActionRequest,
        source: Option<u64>,
        ability_index: Option<usize>,
    },
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TargetInputRequest {
    Player { seat: usize },
    Object { object_id: u64 },
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttackTargetInputRequest {
    Player { seat: usize },
    Planeswalker { object_id: u64 },
    Battle { object_id: u64 },
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AttackerInputRequest {
    pub creature: u64,
    pub target: AttackTargetInputRequest,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BlockerInputRequest {
    pub blocker: u64,
    pub attacker: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DistributionInputRequest {
    pub target: TargetInputRequest,
    pub amount: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CounterAllocationRequest {
    pub index: usize,
    pub count: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PassUntilRequest {
    PhaseEnd,
    TurnEnd,
    NextStackChange,
}

impl From<PassUntilRequest> for PassUntil {
    fn from(until: PassUntilRequest) -> Self {
        match until {
            PassUntilRequest::PhaseEnd => PassUntil::PhaseEnd,
            PassUntilRequest::TurnEnd => PassUntil::TurnEnd,
            PassUntilRequest::NextStackChange => PassUntil::NextStackChange,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ManaPaymentActionRequest {
    Confirm,
    Cancel,
    Activate,
    Auto,
}

impl GameActionPayloadRequest {
    pub fn into_core(self) -> GameActionPayload {
        let tagged = match self {
            GameActionPayloadRequest::PriorityShorthand { action_index } => {
                return GameActionPayload::Priority { action_index };
            }
            GameActionPayloadRequest::Tagged(tagged) => tagged,
        };
        match tagged {
            GameActionPayloadTaggedRequest::Priority { action_index } => GameActionPayload::Priority { action_index },
            GameActionPayloadTaggedRequest::PassUntil { until } => GameActionPayload::PassUntil(until.into()),
            GameActionPayloadTaggedRequest::Boolean { value } => GameActionPayload::Boolean(value),
            GameActionPayloadTaggedRequest::Number { value } => GameActionPayload::Number(value),
            GameActionPayloadTaggedRequest::Text { text } => GameActionPayload::Text(text),
            GameActionPayloadTaggedRequest::Objects { object_ids } => {
                GameActionPayload::Objects(object_ids.into_iter().map(GameObjectId::from_raw).collect())
            }
            GameActionPayloadTaggedRequest::Options { indices } => GameActionPayload::Options(indices),
            GameActionPayloadTaggedRequest::Targets { targets } => {
                GameActionPayload::Targets(targets.into_iter().map(TargetInput::from).collect())
            }
            GameActionPayloadTaggedRequest::Attackers { attackers } => {
                GameActionPayload::Attackers(attackers.into_iter().map(AttackerInput::from).collect())
            }
            GameActionPayloadTaggedRequest::Blockers { blockers } => {
                GameActionPayload::Blockers(blockers.into_iter().map(BlockerInput::from).collect())
            }
            GameActionPayloadTaggedRequest::Distribution { distribution } => {
                GameActionPayload::Distribution(distribution.into_iter().map(DistributionInput::from).collect())
            }
            GameActionPayloadTaggedRequest::Colors { colors } => GameActionPayload::Colors(colors),
            GameActionPayloadTaggedRequest::Counters { counters } => {
                GameActionPayload::Counters(counters.into_iter().map(CounterAllocationInput::from).collect())
            }
            GameActionPayloadTaggedRequest::Partition { object_ids } => {
                GameActionPayload::Partition(object_ids.into_iter().map(GameObjectId::from_raw).collect())
            }
            GameActionPayloadTaggedRequest::Proliferate { permanents, players } => {
                GameActionPayload::Proliferate(ProliferateInput {
                    permanents: permanents.into_iter().map(GameObjectId::from_raw).collect(),
                    players: players.into_iter().map(SeatId::from_index).collect(),
                })
            }
            GameActionPayloadTaggedRequest::ManaPayment {
                action,
                source,
                ability_index,
            } => GameActionPayload::ManaPayment(ManaPaymentInput {
                action: ManaPaymentAction::from(action),
                source: source.map(GameObjectId::from_raw),
                ability_index,
            }),
        }
    }
}

impl From<TargetInputRequest> for TargetInput {
    fn from(target: TargetInputRequest) -> Self {
        match target {
            TargetInputRequest::Player { seat } => TargetInput::Player {
                seat: SeatId::from_index(seat),
            },
            TargetInputRequest::Object { object_id } => TargetInput::Object {
                object_id: GameObjectId::from_raw(object_id),
            },
        }
    }
}

impl From<AttackTargetInputRequest> for AttackTargetInput {
    fn from(target: AttackTargetInputRequest) -> Self {
        match target {
            AttackTargetInputRequest::Player { seat } => AttackTargetInput::Player {
                seat: SeatId::from_index(seat),
            },
            AttackTargetInputRequest::Planeswalker { object_id } => AttackTargetInput::Planeswalker {
                object_id: GameObjectId::from_raw(object_id),
            },
            AttackTargetInputRequest::Battle { object_id } => AttackTargetInput::Battle {
                object_id: GameObjectId::from_raw(object_id),
            },
        }
    }
}

impl From<AttackerInputRequest> for AttackerInput {
    fn from(attacker: AttackerInputRequest) -> Self {
        Self {
            creature: GameObjectId::from_raw(attacker.creature),
            target: AttackTargetInput::from(attacker.target),
        }
    }
}

impl From<BlockerInputRequest> for BlockerInput {
    fn from(blocker: BlockerInputRequest) -> Self {
        Self {
            blocker: GameObjectId::from_raw(blocker.blocker),
            attacker: GameObjectId::from_raw(blocker.attacker),
        }
    }
}

impl From<DistributionInputRequest> for DistributionInput {
    fn from(distribution: DistributionInputRequest) -> Self {
        Self {
            target: TargetInput::from(distribution.target),
            amount: distribution.amount,
        }
    }
}

impl From<CounterAllocationRequest> for CounterAllocationInput {
    fn from(counter: CounterAllocationRequest) -> Self {
        Self {
            index: counter.index,
            count: counter.count,
        }
    }
}

impl From<ManaPaymentActionRequest> for ManaPaymentAction {
    fn from(action: ManaPaymentActionRequest) -> Self {
        match action {
            ManaPaymentActionRequest::Confirm => ManaPaymentAction::Confirm,
            ManaPaymentActionRequest::Cancel => ManaPaymentAction::Cancel,
            ManaPaymentActionRequest::Activate => ManaPaymentAction::Activate,
            ManaPaymentActionRequest::Auto => ManaPaymentAction::Auto,
        }
    }
}

/// Wire cursors are decimal strings so a 64-bit value never loses precision in
/// JSON clients that parse numbers as doubles; legacy bare integers still work.
fn deserialize_optional_cursor<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum RawCursor {
        Number(u64),
        String(String),
    }

    let raw = Option::<RawCursor>::deserialize(deserializer)?;
    match raw {
        None => Ok(None),
        Some(RawCursor::Number(value)) => Ok(Some(value)),
        Some(RawCursor::String(text)) => text
            .trim()
            .parse::<u64>()
            .map(Some)
            .map_err(|_| <D::Error as serde::de::Error>::custom("cursor must be a decimal integer string")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn update_cursor_accepts_string_null_and_legacy_numbers() {
        let from_string: GetGameUpdatesRequest =
            serde_json::from_value(json!({"game_id": "g", "seat_token": "t", "cursor": "9007199254740993"})).unwrap();
        assert_eq!(from_string.cursor, Some(9_007_199_254_740_993));
        let from_number: GetGameUpdatesRequest =
            serde_json::from_value(json!({"game_id": "g", "seat_token": "t", "cursor": 42})).unwrap();
        assert_eq!(from_number.cursor, Some(42));
        let from_null: GetGameUpdatesRequest =
            serde_json::from_value(json!({"game_id": "g", "seat_token": "t", "cursor": null})).unwrap();
        assert_eq!(from_null.cursor, None);
        let missing: GetGameUpdatesRequest =
            serde_json::from_value(json!({"game_id": "g", "seat_token": "t"})).unwrap();
        assert_eq!(missing.cursor, None);
        let invalid = serde_json::from_value::<GetGameUpdatesRequest>(
            json!({"game_id": "g", "seat_token": "t", "cursor": "not-a-number"}),
        );
        assert!(invalid.is_err());
    }

    #[test]
    fn update_cursor_schema_advertises_a_string() {
        let schema = serde_json::to_value(schemars::schema_for!(GetGameUpdatesRequest)).unwrap();
        let cursor = schema["properties"]["cursor"].to_string();
        assert!(cursor.contains("string"), "{cursor}");
        assert!(!cursor.contains("integer"), "cursor schema must not advertise an integer: {cursor}");
    }
}
