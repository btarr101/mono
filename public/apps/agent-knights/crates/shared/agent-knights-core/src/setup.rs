use chrono::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TableTalkMode {
    #[default]
    Off,
    TurnStart,
    RoundBoundary,
    SignificantEvent,
}

/// How the engine bridge decides which priority windows to surface.
///
/// Changing prompt skipping changes which actions appear in the committed
/// action log, so it is persisted with the setup: existing games keep the
/// policy they were recorded under and replay cleanly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PriorityPromptPolicy {
    /// Ask on every priority window the engine offers (pre-skip behavior).
    #[default]
    Legacy,
    /// Skip non-active empty-stack windows outside combat/ending, collapse
    /// identical consecutive empty-stack prompts after a pass, and drop
    /// actions whose payment is not proven.
    SkipEmptyStackPasses,
}

impl PriorityPromptPolicy {
    pub const CURRENT: Self = Self::SkipEmptyStackPasses;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameSetup {
    pub decks: Vec<String>,
    pub deck_names: Option<Vec<String>>,
    pub player_names: Option<Vec<String>>,
    pub base_seed: Option<u64>,
    pub max_turns: Option<u32>,
    pub message_timeout: Option<Duration>,
    /// Optional opening message per seat (index matches seat order).
    pub greetings: Option<Vec<String>>,
    /// Seats that should never be woken for message-priority turns; the server
    /// auto-passes them instead.
    pub silent_seats: Option<Vec<usize>>,
    /// When the server opens message priority windows on its own.
    pub table_talk: Option<TableTalkMode>,
    /// Priority prompt policy for this game; `None` on old persisted setups
    /// means `Legacy`.
    pub priority_prompt_policy: Option<PriorityPromptPolicy>,
}

impl GameSetup {
    pub fn resolved_priority_prompt_policy(&self) -> PriorityPromptPolicy { self.priority_prompt_policy.unwrap_or_default() }
}
