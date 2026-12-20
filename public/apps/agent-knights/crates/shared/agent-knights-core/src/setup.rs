use chrono::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TableTalkMode {
    #[default]
    Off,
    TurnStart,
    RoundBoundary,
    SignificantEvent,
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
}
