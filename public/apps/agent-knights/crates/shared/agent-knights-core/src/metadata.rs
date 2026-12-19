use chrono::{DateTime, Utc};

use crate::ids::{GameId, SeatId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameStatus {
    Running,
    Finished,
    Aborted,
}

impl GameStatus {
    pub fn is_terminal(&self) -> bool {
        match self {
            GameStatus::Running => false,
            GameStatus::Finished => true,
            GameStatus::Aborted => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameOutcome {
    Winner { seat: SeatId, reason: String },
    Draw { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatMetadata {
    pub seat: SeatId,
    pub player_name: String,
    pub deck_name: String,
    pub commanders: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameMetadata {
    pub game_id: GameId,
    pub status: GameStatus,
    pub turn: u32,
    pub phase: String,
    pub step: Option<String>,
    pub active_seat: Option<SeatId>,
    pub priority_seat: Option<SeatId>,
    pub pending_seat: Option<SeatId>,
    pub seats: Vec<SeatMetadata>,
    pub outcome: Option<GameOutcome>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameListPage {
    pub games: Vec<GameMetadata>,
    pub total: usize,
    pub next_offset: Option<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_terminal_only_for_finished_and_aborted() {
        assert!(!GameStatus::Running.is_terminal());
        assert!(GameStatus::Finished.is_terminal());
        assert!(GameStatus::Aborted.is_terminal());
    }
}
