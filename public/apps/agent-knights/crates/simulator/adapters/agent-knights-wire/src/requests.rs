use std::fmt::{self, Display, Formatter};

use agent_knights_core::{GameSetup, TableTalkMode};
use chrono::Duration;
use schemars::JsonSchema;
use serde::Deserialize;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateGameRequestError {
    MessageTimeoutTooLarge,
    ActionTimeoutTooLarge,
}

impl Display for CreateGameRequestError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            CreateGameRequestError::MessageTimeoutTooLarge => formatter.write_str("message_timeout_ms is too large"),
            CreateGameRequestError::ActionTimeoutTooLarge => formatter.write_str("action_timeout_ms is too large"),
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
        Ok(GameSetup {
            decks: self.decks,
            deck_names: self.deck_names,
            player_names: self.player_names,
            base_seed: self.base_seed,
            max_turns: self.max_turns,
            message_timeout,
            action_timeout,
            greetings: self.greetings,
            silent_seats: self.silent_seats,
            table_talk: Some(
                self.table_talk
                    .map(TableTalkMode::from)
                    .unwrap_or(TableTalkMode::RoundBoundary),
            ),
            priority_prompt_policy: None,
            simulator_revision: None,
            deck_sources: None,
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
}
