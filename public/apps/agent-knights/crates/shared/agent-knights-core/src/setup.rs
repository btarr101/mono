use chrono::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameSetup {
    pub decks: Vec<String>,
    pub deck_names: Option<Vec<String>>,
    pub player_names: Option<Vec<String>>,
    pub base_seed: Option<u64>,
    pub max_turns: Option<u32>,
    pub message_timeout: Option<Duration>,
}
