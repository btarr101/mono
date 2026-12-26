use std::sync::Arc;

use agent_knights_agent_tools::{
    AgentTools, GameActionsViewDto, GameStatusDto, GetGameActionsRequest, GetGameUpdatesRequest, UpdateEventDto,
};
use agent_knights_core::{SEAT_STARTUP_PROMPT_MAX_CHARS, SeatToken};
use tokio::sync::watch;

use crate::{
    error::AgentError,
    provider::{ChatMessage, ChatModel, ChatRequest, ChatRole},
    status::{AgentRunStateKind, StatusHandle},
    tools::IntegratedToolbox,
};

/// Maximum length (in characters) of a user-supplied seat startup prompt.
pub const MAX_STARTUP_PROMPT_CHARS: usize = SEAT_STARTUP_PROMPT_MAX_CHARS;
/// Default token budget for trimmed conversation history (system prompt counts separately).
pub const DEFAULT_MAX_CONTEXT_TOKENS: usize = 24_000;

const INTEGRATED_SEAT_PROMPT: &str = include_str!("../prompts/integrated-seat-agent.md");

#[derive(Clone, Debug)]
pub struct AgentSessionConfig {
    /// Long-poll timeout for the seat update stream, in milliseconds.
    pub update_timeout_ms: u64,
    /// Maximum model/tool iterations for one event turn before a reminder.
    pub max_tool_iterations: usize,
    /// Maximum failed/empty model turns before leaving the action to the server deadline.
    pub max_reminders: usize,
    /// Token budget for trimmed conversation history (system prompt counts separately).
    /// Messages are dropped oldest-first at a user-turn boundary until the history fits.
    pub max_context_tokens: usize,
    /// Optional per-seat persona/strategy prompt appended to the base prompt.
    pub startup_prompt: Option<String>,
}

impl Default for AgentSessionConfig {
    fn default() -> Self {
        Self {
            update_timeout_ms: 15_000,
            max_tool_iterations: 8,
            max_reminders: 2,
            max_context_tokens: DEFAULT_MAX_CONTEXT_TOKENS,
            startup_prompt: None,
        }
    }
}

pub fn validate_startup_prompt(prompt: Option<String>) -> Result<Option<String>, AgentError> {
    let prompt = prompt.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty());
    match prompt {
        Some(prompt) if prompt.chars().count() > MAX_STARTUP_PROMPT_CHARS => Err(AgentError::Config(format!(
            "startup_prompt exceeds {MAX_STARTUP_PROMPT_CHARS} characters"
        ))),
        other => Ok(other),
    }
}

fn system_prompt(startup_prompt: Option<&str>) -> String {
    match startup_prompt {
        Some(prompt) => format!("{INTEGRATED_SEAT_PROMPT}\n\n## Player persona and strategy (from the game host)\n{prompt}"),
        None => INTEGRATED_SEAT_PROMPT.to_owned(),
    }
}

/// Drive one integrated seat until the game ends or the session is cancelled.
/// The seat token is injected into server tools only and never enters model
/// prompts or tool results.
pub async fn run_seat_agent(
    tools: AgentTools,
    seat_token: SeatToken,
    model: Arc<dyn ChatModel>,
    config: AgentSessionConfig,
    status: StatusHandle,
    mut cancel: watch::Receiver<bool>,
) -> Result<(), AgentError> {
    let startup_prompt = validate_startup_prompt(config.startup_prompt.clone())?;
    let toolbox = IntegratedToolbox::new(tools, seat_token.as_str());
    let update_timeout_ms = config.update_timeout_ms.clamp(1_000, 120_000);
    let tool_definitions = IntegratedToolbox::definitions();
    let mut history = vec![ChatMessage::system(system_prompt(startup_prompt.as_deref()))];
    let mut cursor: Option<u64> = None;

    loop {
        if *cancel.borrow() {
            return Ok(());
        }
        status.set(AgentRunStateKind::Waiting, None);
        let updates_request = GetGameUpdatesRequest {
            game_id: None,
            seat_token: toolbox.seat_token.clone(),
            cursor,
            timeout_ms: Some(update_timeout_ms),
        };
        let batch = tokio::select! {
            _ = wait_cancelled(&mut cancel) => return Ok(()),
            result = toolbox.tools.get_game_updates(updates_request) => result?,
        };
        cursor = Some(batch.cursor);
        if !matches!(batch.metadata.status, GameStatusDto::Running) {
            return Ok(());
        }

        let mut triggers = Vec::new();
        let mut finished = false;
        for event in &batch.events {
            match event {
                UpdateEventDto::GameActionPending { action } => {
                    let details = encode_toon(action)?;
                    triggers.push(format!(
                        "A pending game action is waiting for your seat. Submit it with submit_game_action before its expires_at deadline. Pending action:\n{details}"
                    ));
                }
                UpdateEventDto::MessagePriority { .. } => {
                    let details = encode_toon(event)?;
                    triggers.push(format!(
                        "The table is waiting on your message priority turn. Reply with send_game_message or pass with pass_game_message_priority before expires_at. Details:\n{details}"
                    ));
                }
                UpdateEventDto::GameFinished { .. } => {
                    finished = true;
                }
                UpdateEventDto::MessagePosted { .. }
                | UpdateEventDto::MessagePriorityExpired { .. }
                | UpdateEventDto::MessageRoundClosed { .. } => {}
            }
        }
        if finished {
            return Ok(());
        }
        if triggers.is_empty() {
            continue;
        }
        history.push(ChatMessage::user(triggers.join("\n\n")));

        for reminder in 0..=config.max_reminders {
            status.set(AgentRunStateKind::Thinking, None);
            for _ in 0..config.max_tool_iterations.max(1) {
                if *cancel.borrow() {
                    return Ok(());
                }
                let request = ChatRequest {
                    messages: history.clone(),
                    tools: tool_definitions.clone(),
                };
                let response = tokio::select! {
                    _ = wait_cancelled(&mut cancel) => return Ok(()),
                    result = model.complete(request) => result?,
                };
                let assistant = response.message;
                let tool_calls = assistant.tool_calls.clone().unwrap_or_default();
                history.push(assistant);
                if tool_calls.is_empty() {
                    break;
                }
                status.set(AgentRunStateKind::Acting, None);
                for call in tool_calls {
                    let content = match toolbox.execute(&call.function.name, &call.function.arguments).await {
                        Ok(text) => text,
                        Err(error) => format!("Error: {error}"),
                    };
                    history.push(ChatMessage::tool(call.id, content));
                }
            }
            trim_history(&mut history, config.max_context_tokens);

            let actions = toolbox
                .tools
                .get_game_actions(GetGameActionsRequest {
                    game_id: None,
                    seat_token: toolbox.seat_token.clone(),
                })
                .await?;
            let reminder_text = match &actions {
                GameActionsViewDto::Pending { action } => Some(format!(
                    "You still have a pending game action (action_id {}). Call get_game_actions for its choices and submit_game_action with the matching action_id and payload before {}.",
                    action.action_id,
                    action
                        .expires_at
                        .map(|expires_at| expires_at.to_rfc3339())
                        .unwrap_or_else(|| "the deadline".to_owned())
                )),
                GameActionsViewDto::MessagePending { .. } => Some(
                    "The table is still waiting on your message priority turn. Call send_game_message to reply or pass_game_message_priority to pass."
                        .to_owned(),
                ),
                GameActionsViewDto::Waiting | GameActionsViewDto::Eliminated | GameActionsViewDto::Terminal { .. } => None,
            };
            let Some(reminder_text) = reminder_text else {
                break;
            };
            if reminder < config.max_reminders {
                history.push(ChatMessage::user(reminder_text));
            } else {
                eprintln!(
                    "agent warning: pending decision remained unanswered after {} model turn(s); leaving it to the server deadline",
                    config.max_reminders + 1
                );
                break;
            }
        }
        trim_history(&mut history, config.max_context_tokens);
        status.set(AgentRunStateKind::Waiting, None);
    }
}

async fn wait_cancelled(cancel: &mut watch::Receiver<bool>) {
    if *cancel.borrow() {
        return;
    }
    // A closed sender means the harness dropped the session; treat it as cancel.
    let _ = cancel.changed().await;
}

/// Rough token estimate for one message: ~4 chars per token plus per-message
/// role framing overhead, counting tool-call names/arguments as well as content.
fn estimate_message_tokens(message: &ChatMessage) -> usize {
    let mut chars = message.content.as_deref().map_or(0, |text| text.chars().count());
    for call in message.tool_calls.iter().flatten() {
        chars += call.function.name.chars().count() + call.function.arguments.chars().count() + 16;
    }
    chars.div_ceil(4) + 8
}

fn estimate_history_tokens(history: &[ChatMessage]) -> usize { history.iter().map(estimate_message_tokens).sum() }

/// Keep the system prompt and the newest history that fits the token budget,
/// cutting at a user-message boundary so assistant tool-call/tool-result pairs
/// are never split. Dropped turns are not summarized.
fn trim_history(history: &mut Vec<ChatMessage>, max_tokens: usize) {
    if history.len() <= 1 {
        return;
    }
    let max_tokens = max_tokens.max(1);
    if estimate_history_tokens(&history[1..]) <= max_tokens {
        return;
    }
    let mut cut = 1;
    let mut suffix: usize = history[1..].iter().map(estimate_message_tokens).sum();
    while cut < history.len() && suffix > max_tokens {
        suffix -= estimate_message_tokens(&history[cut]);
        cut += 1;
    }
    while cut < history.len() && !matches!(history[cut].role, ChatRole::User) {
        cut += 1;
    }
    if cut >= history.len() {
        cut = history.len().saturating_sub(1);
    }
    if cut > 1 {
        history.drain(1..cut);
    }
}

fn encode_toon<T: serde::Serialize>(value: &T) -> Result<String, AgentError> {
    toon_format::encode_default(value).map_err(|error| AgentError::Provider(format!("encode update: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{FunctionCall, ToolCall};

    #[test]
    fn trim_history_keeps_everything_under_the_token_budget() {
        let mut history = vec![ChatMessage::system("sys"), ChatMessage::user("one"), ChatMessage::user("two")];
        let before = history.clone();
        trim_history(&mut history, 10_000);
        assert_eq!(history, before);
    }

    #[test]
    fn trim_history_drops_oldest_turns_by_tokens_not_message_count() {
        let mut history = vec![ChatMessage::system("sys")];
        for index in 0..60 {
            history.push(ChatMessage::user(format!("turn {index} {}", "x".repeat(200))));
            history.push(ChatMessage::assistant(Some("ok".to_owned()), Vec::new()));
        }
        let budget = 2_400;
        trim_history(&mut history, budget);
        assert!(history.len() > 50, "token budget keeps more short turns than the old 40-message cap");
        assert!(history.len() < 121);
        assert_eq!(history[0].role, ChatRole::System);
        assert!(matches!(history[1].role, ChatRole::User), "trim must cut at a user boundary");
        assert!(estimate_history_tokens(&history[1..]) <= budget);
    }

    #[test]
    fn trim_history_never_splits_tool_call_pairs() {
        let call = ToolCall {
            id: "c1".to_owned(),
            kind: "function".to_owned(),
            function: FunctionCall {
                name: "get_game_state".to_owned(),
                arguments: "{}".to_owned(),
            },
        };
        let mut history = vec![
            ChatMessage::system("sys"),
            ChatMessage::user(format!("old {}", "y".repeat(400))),
            ChatMessage::assistant(Some(format!("old answer {}", "z".repeat(400))), Vec::new()),
            ChatMessage::user("current turn".to_owned()),
            ChatMessage::assistant(None, vec![call]),
            ChatMessage::tool("c1", "result".to_owned()),
        ];
        trim_history(&mut history, 200);
        assert_eq!(history[0].role, ChatRole::System);
        assert_eq!(history[1].role, ChatRole::User);
        assert_eq!(history[1].content.as_deref(), Some("current turn"));
        assert_eq!(history[2].role, ChatRole::Assistant);
        assert_eq!(history[3].role, ChatRole::Tool);
    }
}
