//! Model-facing tool definitions and execution for an integrated seat agent.
//!
//! Seat credentials are owned by the server and injected internally; the model
//! never sees or supplies tokens, and exposed schemas contain no credential
//! fields.

use agent_knights_agent_tools::{
    AgentTools, GameActionPayloadRequest, GetGameActionsRequest, GetGameHistoryRequest, GetGameMessagesRequest,
    GetGameStateRequest, GetThoughtsRequest, PassGameMessagePriorityRequest, RecordThoughtRequest, SearchCardsRequest,
    SendGameMessageRequest, SubmitGameActionRequest,
};
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::provider::ToolDefinition;

const GET_GAME_STATE_DESCRIPTION: &str =
    "Read your seat's current game state: your hand, battlefield, life totals, stack, and current Round/Turn. No arguments.";
const GET_GAME_ACTIONS_DESCRIPTION: &str = "Read your seat's pending game action (choices, submission_template, next_step, expires_at) or waiting/terminal state. No arguments.";
const GET_GAME_HISTORY_DESCRIPTION: &str = "Read a page of game history visible to your seat (optional offset/limit).";
const GET_GAME_MESSAGES_DESCRIPTION: &str =
    "Read a page of the public message board and any active message priority round (optional after/limit).";
const RECORD_THOUGHT_DESCRIPTION: &str =
    "Record a private thought in your seat journal for your turn plan, reasoning, or final summary.";
const GET_THOUGHTS_DESCRIPTION: &str = "Read a page of your seat journal (optional after/limit).";
const SEND_GAME_MESSAGE_DESCRIPTION: &str =
    "Post a public table-talk message to the table; keep it to 1-2 short sentences tied to the current board.";
const PASS_GAME_MESSAGE_PRIORITY_DESCRIPTION: &str =
    "Pass your message priority turn when the table is waiting on you. No arguments.";
const SEARCH_CARDS_DESCRIPTION: &str = "Search the server's local Scryfall oracle card data (the same cards.json the engine uses) for oracle text, card identity, and card lookup. Provide at least one filter: query (contains match across name, oracle text, and type line), name, oracle_text, type_line (case-insensitive contains), colors and color_identity (cards whose colors are within these letters: W, U, B, R, G; colorless counts as within any list), mana_value_min and mana_value_max (inclusive), and format (Scryfall legality key such as commander). Paginated: limit defaults to 20 and is capped at 50; use offset and next_offset to page. Results omit image URIs.";
const SUBMIT_GAME_ACTION_DESCRIPTION: &str = "Submit your decision for the pending game action. Use the action_id and payload shape from get_game_actions submission_template; thought is required for significant actions and is recorded in your journal.";

#[derive(Debug, Default, Deserialize, JsonSchema)]
struct EmptyArgs {}

#[derive(Debug, Deserialize, JsonSchema)]
struct GetGameHistoryArgs {
    offset: Option<usize>,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct GetGameMessagesArgs {
    after: Option<u64>,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct GetThoughtsArgs {
    after: Option<u64>,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct RecordThoughtArgs {
    text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SendGameMessageArgs {
    text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SubmitGameActionArgs {
    /// Pending action id from get_game_actions.
    action_id: String,
    /// Kind-appropriate action payload (priority shorthand or tagged payload).
    action: GameActionPayloadRequest,
    /// Required for significant submissions; recorded in your journal.
    thought: Option<String>,
}

/// Seat-scoped tool executor. The seat token lives here and is never exposed to
/// the model.
#[derive(Clone)]
pub struct IntegratedToolbox {
    pub(crate) tools: AgentTools,
    pub(crate) seat_token: String,
}

impl IntegratedToolbox {
    pub fn new(tools: AgentTools, seat_token: impl Into<String>) -> Self {
        Self {
            tools,
            seat_token: seat_token.into(),
        }
    }

    pub fn definitions() -> Vec<ToolDefinition> {
        vec![
            function_tool::<EmptyArgs>("get_game_state", GET_GAME_STATE_DESCRIPTION),
            function_tool::<EmptyArgs>("get_game_actions", GET_GAME_ACTIONS_DESCRIPTION),
            function_tool::<GetGameHistoryArgs>("get_game_history", GET_GAME_HISTORY_DESCRIPTION),
            function_tool::<GetGameMessagesArgs>("get_game_messages", GET_GAME_MESSAGES_DESCRIPTION),
            function_tool::<RecordThoughtArgs>("record_thought", RECORD_THOUGHT_DESCRIPTION),
            function_tool::<GetThoughtsArgs>("get_thoughts", GET_THOUGHTS_DESCRIPTION),
            function_tool::<SendGameMessageArgs>("send_game_message", SEND_GAME_MESSAGE_DESCRIPTION),
            function_tool::<EmptyArgs>("pass_game_message_priority", PASS_GAME_MESSAGE_PRIORITY_DESCRIPTION),
            function_tool::<SearchCardsRequest>("search_cards", SEARCH_CARDS_DESCRIPTION),
            function_tool::<SubmitGameActionArgs>("submit_game_action", SUBMIT_GAME_ACTION_DESCRIPTION),
        ]
    }

    /// Execute a model tool call and return the TOON-encoded result text.
    pub async fn execute(&self, name: &str, arguments: &str) -> Result<String, String> {
        match name {
            "get_game_state" => {
                let _: EmptyArgs = parse_args(name, arguments)?;
                let response = self
                    .tools
                    .get_game_state(GetGameStateRequest {
                        game_id: None,
                        token: Some(self.seat_token.clone()),
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                encode(&response)
            }
            "get_game_actions" => {
                let _: EmptyArgs = parse_args(name, arguments)?;
                let response = self
                    .tools
                    .get_game_actions(GetGameActionsRequest {
                        game_id: None,
                        seat_token: self.seat_token.clone(),
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                encode(&response)
            }
            "get_game_history" => {
                let args: GetGameHistoryArgs = parse_args(name, arguments)?;
                let response = self
                    .tools
                    .get_game_history(GetGameHistoryRequest {
                        game_id: None,
                        token: Some(self.seat_token.clone()),
                        offset: args.offset,
                        limit: args.limit,
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                encode(&response)
            }
            "get_game_messages" => {
                let args: GetGameMessagesArgs = parse_args(name, arguments)?;
                let response = self
                    .tools
                    .get_game_messages(GetGameMessagesRequest {
                        game_id: None,
                        token: Some(self.seat_token.clone()),
                        after: args.after,
                        limit: args.limit,
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                encode(&response)
            }
            "record_thought" => {
                let args: RecordThoughtArgs = parse_args(name, arguments)?;
                let response = self
                    .tools
                    .record_thought(RecordThoughtRequest {
                        seat_token: self.seat_token.clone(),
                        text: args.text,
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                encode(&response)
            }
            "get_thoughts" => {
                let args: GetThoughtsArgs = parse_args(name, arguments)?;
                let response = self
                    .tools
                    .get_thoughts(GetThoughtsRequest {
                        seat_token: self.seat_token.clone(),
                        after: args.after,
                        limit: args.limit,
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                encode(&response)
            }
            "send_game_message" => {
                let args: SendGameMessageArgs = parse_args(name, arguments)?;
                let response = self
                    .tools
                    .send_game_message(SendGameMessageRequest {
                        game_id: None,
                        seat_token: self.seat_token.clone(),
                        text: args.text,
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                encode(&response)
            }
            "pass_game_message_priority" => {
                let _: EmptyArgs = parse_args(name, arguments)?;
                let response = self
                    .tools
                    .pass_game_message_priority(PassGameMessagePriorityRequest {
                        game_id: None,
                        seat_token: self.seat_token.clone(),
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                encode(&response)
            }
            "search_cards" => {
                let args: SearchCardsRequest = parse_args(name, arguments)?;
                let response = self.tools.search_cards(args).await.map_err(|error| error.to_string())?;
                encode(&response)
            }
            "submit_game_action" => {
                let args: SubmitGameActionArgs = parse_args(name, arguments)?;
                let response = self
                    .tools
                    .submit_game_action(SubmitGameActionRequest {
                        game_id: None,
                        seat_token: self.seat_token.clone(),
                        action_id: args.action_id,
                        action: args.action,
                        thought: args.thought,
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                encode(&response)
            }
            other => Err(format!("unknown tool `{other}`")),
        }
    }
}

fn function_tool<T: JsonSchema>(name: &str, description: &str) -> ToolDefinition {
    let parameters = serde_json::to_value(schema_for!(T)).unwrap_or_else(|_| serde_json::json!({ "type": "object" }));
    ToolDefinition::function(name, description, parameters)
}

fn parse_args<T: DeserializeOwned>(name: &str, arguments: &str) -> Result<T, String> {
    let value: Value = if arguments.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        serde_json::from_str(arguments).map_err(|error| format!("{name}: invalid JSON arguments: {error}"))?
    };
    serde_json::from_value(value).map_err(|error| format!("{name}: invalid arguments: {error}"))
}

fn encode<T: Serialize>(value: &T) -> Result<String, String> {
    toon_format::encode_default(value).map_err(|error| format!("encode tool result: {error}"))
}
