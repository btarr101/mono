use std::fmt::{self, Display, Formatter};

use agent_knights_core::{
    GameSetup, NarrationSettings, SeatAgentKind, SeatAgentSettings, SeatSetup, TTS_SPEED_MAX, TTS_SPEED_MIN, TableTalkMode,
};
use chrono::Duration;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Shared create-game request shape for both adapters. Defaults live here so
/// web and MCP cannot drift.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreateGameRequest {
    /// 2 to 4 deck inputs in seat order: raw decklist text, a file path, or a Moxfield/Archidekt deck URL.
    pub decks: Vec<String>,
    /// Optional display names matching decks length.
    pub deck_names: Option<Vec<String>>,
    /// Optional player names matching decks length.
    pub player_names: Option<Vec<String>>,
    /// Optional engine RNG seed.
    pub base_seed: Option<u64>,
    /// Optional maximum turns before the game is aborted.
    pub max_turns: Option<u32>,
    /// Optional message priority round timeout in milliseconds.
    pub message_timeout_ms: Option<u64>,
    /// Optional pending-action deadline in milliseconds (default 120000; 0 disables).
    pub action_timeout_ms: Option<u64>,
    /// Optional opening message per seat (index matches seat order).
    pub greetings: Option<Vec<String>>,
    /// Optional seat indices that should auto-pass message priority turns.
    pub silent_seats: Option<Vec<usize>>,
    /// When the server opens message priority windows on its own. Defaults to `round_boundary`.
    pub table_talk: Option<TableTalkModeRequest>,
    /// Optional per-game narration setting; omit for server defaults (enabled with server speed/instructions).
    pub tts: Option<NarrationSettingsDto>,
    /// Optional per-seat agent mode (index matches seat order): omitted entries are external; integrated seats get an optional startup prompt (max 2000 characters).
    pub seat_agents: Option<Vec<SeatAgentSettingsDto>>,
    /// Optional seat indices whose client passes priority except in its own main phase with an empty
    /// stack, or when another player controls the top of the stack. In most other windows the
    /// engine passes for these seats without computing their menus. The game is the same as long
    /// as the client really does pass in those windows. Only builds with the `ironsmith-menu-skip`
    /// feature skip menus; other builds accept this field and ask as usual. Requires an auto-pass
    /// simulator revision (`AutoResolveV1` or newer); out-of-range indices fail creation.
    pub lazy_priority_seats: Option<Vec<usize>>,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TableTalkModeRequest {
    Off,
    TurnStart,
    RoundBoundary,
    SignificantEvent,
}

/// Shared narration setting shape for create/update requests and setup
/// summaries. Disabled carries no generation overrides.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum NarrationSettingsDto {
    Disabled,
    Enabled {
        #[serde(default)]
        speed: Option<f32>,
        #[serde(default)]
        instructions: Option<String>,
    },
}

impl From<NarrationSettingsDto> for NarrationSettings {
    fn from(dto: NarrationSettingsDto) -> Self {
        match dto {
            NarrationSettingsDto::Disabled => NarrationSettings::Disabled,
            NarrationSettingsDto::Enabled { speed, instructions } => NarrationSettings::Enabled { speed, instructions },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SeatAgentKindDto {
    #[default]
    External,
    Integrated,
}

impl From<SeatAgentKindDto> for SeatAgentKind {
    fn from(kind: SeatAgentKindDto) -> Self {
        match kind {
            SeatAgentKindDto::External => SeatAgentKind::External,
            SeatAgentKindDto::Integrated => SeatAgentKind::Integrated,
        }
    }
}

impl From<SeatAgentKind> for SeatAgentKindDto {
    fn from(kind: SeatAgentKind) -> Self {
        match kind {
            SeatAgentKind::External => SeatAgentKindDto::External,
            SeatAgentKind::Integrated => SeatAgentKindDto::Integrated,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SeatAgentSettingsDto {
    #[serde(default)]
    pub kind: SeatAgentKindDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_prompt: Option<String>,
}

impl From<&SeatAgentSettings> for SeatAgentSettingsDto {
    fn from(settings: &SeatAgentSettings) -> Self {
        Self {
            kind: SeatAgentKindDto::from(settings.kind),
            startup_prompt: settings.startup_prompt.clone(),
        }
    }
}

impl From<SeatAgentSettingsDto> for SeatAgentSettings {
    fn from(settings: SeatAgentSettingsDto) -> Self {
        Self {
            kind: SeatAgentKind::from(settings.kind),
            startup_prompt: settings.startup_prompt,
        }
    }
}

impl From<&NarrationSettings> for NarrationSettingsDto {
    fn from(settings: &NarrationSettings) -> Self {
        match settings {
            NarrationSettings::Disabled => NarrationSettingsDto::Disabled,
            NarrationSettings::Enabled { speed, instructions } => NarrationSettingsDto::Enabled {
                speed: *speed,
                instructions: instructions.clone(),
            },
        }
    }
}

impl From<TableTalkModeRequest> for TableTalkMode {
    fn from(mode: TableTalkModeRequest) -> Self {
        match mode {
            TableTalkModeRequest::Off => TableTalkMode::Off,
            TableTalkModeRequest::TurnStart => TableTalkMode::TurnStart,
            TableTalkModeRequest::RoundBoundary => TableTalkMode::RoundBoundary,
            TableTalkModeRequest::SignificantEvent => TableTalkMode::SignificantEvent,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateGameRequestError {
    MessageTimeoutTooLarge,
    ActionTimeoutTooLarge,
    TtsSpeedOutOfRange,
    SeatFieldLengthMismatch {
        field: &'static str,
        expected: usize,
        got: usize,
    },
    SilentSeatOutOfRange {
        seat: usize,
        seat_count: usize,
    },
    InvalidSeatAgent(String),
}

impl Display for CreateGameRequestError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            CreateGameRequestError::MessageTimeoutTooLarge => formatter.write_str("message_timeout_ms is too large"),
            CreateGameRequestError::ActionTimeoutTooLarge => formatter.write_str("action_timeout_ms is too large"),
            CreateGameRequestError::TtsSpeedOutOfRange => {
                write!(formatter, "tts_speed must be between {TTS_SPEED_MIN} and {TTS_SPEED_MAX}")
            }
            CreateGameRequestError::SeatFieldLengthMismatch { field, expected, got } => {
                write!(formatter, "{field} must have one entry per seat ({expected}), got {got}")
            }
            CreateGameRequestError::SilentSeatOutOfRange { seat, seat_count } => {
                write!(formatter, "silent seat {seat} is out of range for {seat_count} seats")
            }
            CreateGameRequestError::InvalidSeatAgent(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for CreateGameRequestError {}

impl CreateGameRequest {
    pub fn into_setup(self) -> Result<GameSetup, CreateGameRequestError> {
        let message_timeout = self
            .message_timeout_ms
            .map(milliseconds)
            .transpose()
            .map_err(|_| CreateGameRequestError::MessageTimeoutTooLarge)?;
        let action_timeout = self
            .action_timeout_ms
            .map(milliseconds)
            .transpose()
            .map_err(|_| CreateGameRequestError::ActionTimeoutTooLarge)?;
        let tts = match self.tts {
            None => None,
            Some(tts) => Some(
                NarrationSettings::from(tts)
                    .normalized()
                    .map_err(|_| CreateGameRequestError::TtsSpeedOutOfRange)?,
            ),
        };
        let seat_count = self.decks.len();
        let per_seat =
            |field: &'static str, values: Option<Vec<String>>| -> Result<Vec<Option<String>>, CreateGameRequestError> {
                match values {
                    None => Ok(vec![None; seat_count]),
                    Some(values) if values.len() == seat_count => Ok(values.into_iter().map(Some).collect()),
                    Some(values) => Err(CreateGameRequestError::SeatFieldLengthMismatch {
                        field,
                        expected: seat_count,
                        got: values.len(),
                    }),
                }
            };
        let deck_names = per_seat("deck_names", self.deck_names)?;
        let player_names = per_seat("player_names", self.player_names)?;
        let greetings = per_seat("greetings", self.greetings)?;
        let seat_agents = match self.seat_agents {
            None => vec![SeatAgentSettings::default(); seat_count],
            Some(values) if values.len() == seat_count => values
                .into_iter()
                .map(|settings| {
                    SeatAgentSettings::from(settings)
                        .normalized()
                        .map_err(|error| CreateGameRequestError::InvalidSeatAgent(error.to_string()))
                })
                .collect::<Result<Vec<_>, _>>()?,
            Some(values) => {
                return Err(CreateGameRequestError::SeatFieldLengthMismatch {
                    field: "seat_agents",
                    expected: seat_count,
                    got: values.len(),
                });
            }
        };
        let mut silent = vec![false; seat_count];
        if let Some(indices) = self.silent_seats {
            for index in indices {
                let Some(slot) = silent.get_mut(index) else {
                    return Err(CreateGameRequestError::SilentSeatOutOfRange { seat: index, seat_count });
                };
                *slot = true;
            }
        }
        let seats = self
            .decks
            .into_iter()
            .zip(deck_names)
            .zip(player_names)
            .zip(greetings)
            .zip(silent)
            .zip(seat_agents)
            .map(|(((((deck, deck_name), player_name), greeting), silent), agent)| SeatSetup {
                deck,
                deck_name,
                player_name,
                greeting,
                silent,
                deck_source: None,
                agent,
            })
            .collect();
        Ok(GameSetup {
            seats,
            base_seed: self.base_seed,
            max_turns: self.max_turns,
            message_timeout,
            action_timeout,
            table_talk: Some(
                self.table_talk
                    .map(TableTalkMode::from)
                    .unwrap_or(TableTalkMode::RoundBoundary),
            ),
            tts,
            priority_prompt_policy: None,
            simulator_revision: None,
            simulator_revision_segments: None,
            lazy_priority_seats: self.lazy_priority_seats,
        })
    }
}

fn milliseconds(raw: u64) -> Result<Duration, ()> { i64::try_from(raw).map(Duration::milliseconds).map_err(|_| ()) }

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn seat_agents_default_external_and_validate_prompts() {
        let request: CreateGameRequest = serde_json::from_value(json!({ "decks": ["a", "b"] })).unwrap();
        let setup = request.into_setup().unwrap();
        assert!(setup.seats.iter().all(|seat| seat.agent.kind == SeatAgentKind::External));

        let request: CreateGameRequest = serde_json::from_value(json!({
            "decks": ["a", "b"],
            "seat_agents": [
                { "kind": "integrated", "startup_prompt": "  play control  " },
                { "kind": "external", "startup_prompt": "ignored" }
            ]
        }))
        .unwrap();
        let setup = request.into_setup().unwrap();
        assert_eq!(
            setup.seats[0].agent,
            SeatAgentSettings {
                kind: SeatAgentKind::Integrated,
                startup_prompt: Some("play control".to_owned()),
            }
        );
        assert_eq!(setup.seats[1].agent, SeatAgentSettings::default());

        let too_long: CreateGameRequest = serde_json::from_value(json!({
            "decks": ["a", "b"],
            "seat_agents": [
                { "kind": "integrated", "startup_prompt": "x".repeat(2001) },
                { "kind": "external" }
            ]
        }))
        .unwrap();
        assert!(matches!(
            too_long.into_setup().unwrap_err(),
            CreateGameRequestError::InvalidSeatAgent(_)
        ));

        let wrong_len: CreateGameRequest = serde_json::from_value(json!({
            "decks": ["a", "b"],
            "seat_agents": [{ "kind": "integrated" }]
        }))
        .unwrap();
        assert_eq!(
            wrong_len.into_setup().unwrap_err(),
            CreateGameRequestError::SeatFieldLengthMismatch {
                field: "seat_agents",
                expected: 2,
                got: 1,
            }
        );
    }

    #[test]
    fn table_talk_defaults_to_round_boundary_for_all_adapters() {
        let request: CreateGameRequest = serde_json::from_value(json!({ "decks": ["a", "b"] })).unwrap();
        let setup = request.into_setup().unwrap();
        assert_eq!(setup.table_talk, Some(TableTalkMode::RoundBoundary));
    }

    #[test]
    fn explicit_table_talk_and_timeouts_map_through() {
        let request: CreateGameRequest = serde_json::from_value(json!({
            "decks": ["a", "b"],
            "table_talk": "off",
            "message_timeout_ms": 1500,
            "action_timeout_ms": 0
        }))
        .unwrap();
        let setup = request.into_setup().unwrap();
        assert_eq!(setup.table_talk, Some(TableTalkMode::Off));
        assert_eq!(setup.message_timeout, Some(Duration::milliseconds(1500)));
        assert_eq!(setup.action_timeout, Some(Duration::zero()));
    }

    #[test]
    fn tts_settings_are_algebraic_and_speed_is_validated() {
        let request: CreateGameRequest = serde_json::from_value(json!({
            "decks": ["a", "b"],
            "tts": { "state": "enabled", "speed": 1.25, "instructions": "  deliver calmly  " }
        }))
        .unwrap();
        let setup = request.into_setup().unwrap();
        assert_eq!(
            setup.tts,
            Some(NarrationSettings::Enabled {
                speed: Some(1.25),
                instructions: Some("deliver calmly".to_owned()),
            })
        );

        let request: CreateGameRequest = serde_json::from_value(json!({
            "decks": ["a", "b"],
            "tts": { "state": "disabled" }
        }))
        .unwrap();
        assert_eq!(request.into_setup().unwrap().tts, Some(NarrationSettings::Disabled));

        let request: CreateGameRequest = serde_json::from_value(json!({
            "decks": ["a", "b"],
            "tts": { "state": "enabled", "speed": 9.0 }
        }))
        .unwrap();
        assert_eq!(request.into_setup().unwrap_err(), CreateGameRequestError::TtsSpeedOutOfRange);
    }

    #[test]
    fn seat_fields_map_per_seat_and_reject_bad_shapes() {
        let request: CreateGameRequest = serde_json::from_value(json!({
            "decks": ["a", "b"],
            "player_names": ["Alice"]
        }))
        .unwrap();
        assert_eq!(
            request.into_setup().unwrap_err(),
            CreateGameRequestError::SeatFieldLengthMismatch {
                field: "player_names",
                expected: 2,
                got: 1,
            }
        );

        let request: CreateGameRequest = serde_json::from_value(json!({
            "decks": ["a", "b"],
            "silent_seats": [2]
        }))
        .unwrap();
        assert_eq!(
            request.into_setup().unwrap_err(),
            CreateGameRequestError::SilentSeatOutOfRange { seat: 2, seat_count: 2 }
        );

        let request: CreateGameRequest = serde_json::from_value(json!({
            "decks": ["a", "b"],
            "deck_names": ["A", "B"],
            "greetings": ["hi", ""],
            "silent_seats": [1]
        }))
        .unwrap();
        let setup = request.into_setup().unwrap();
        assert_eq!(setup.seats.len(), 2);
        assert_eq!(setup.seats[0].deck_name.as_deref(), Some("A"));
        assert_eq!(setup.seats[1].greeting.as_deref(), Some(""));
        assert!(!setup.seats[0].silent);
        assert!(setup.seats[1].silent);
    }
}
