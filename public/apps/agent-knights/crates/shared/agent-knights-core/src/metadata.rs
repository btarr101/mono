use chrono::{DateTime, Utc};

use crate::ids::{GameId, SeatId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TurnPosition {
    pub round: u32,
    pub turn: u32,
}

/// Convert a monotonic engine turn number into an MTG round/turn pair:
/// round increments after every full pass through the seats and turn is the
/// 1-based position within that rotation.
pub fn turn_position(total_turn_number: u32, seat_count: usize) -> TurnPosition {
    if total_turn_number == 0 || seat_count == 0 {
        return TurnPosition::default();
    }
    let seats = seat_count as u32;
    let zero_based = total_turn_number - 1;
    TurnPosition {
        round: zero_based / seats + 1,
        turn: zero_based % seats + 1,
    }
}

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

/// One closed terminal state for a concluded game. A game that is still
/// running has no `GameTerminal` at all, so `outcome` and `error` can never
/// disagree with `status`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameTerminal {
    Finished { outcome: GameOutcome },
    Aborted { error: String },
}

impl GameTerminal {
    pub fn status(&self) -> GameStatus {
        match self {
            GameTerminal::Finished { .. } => GameStatus::Finished,
            GameTerminal::Aborted { .. } => GameStatus::Aborted,
        }
    }

    pub fn outcome(&self) -> Option<&GameOutcome> {
        match self {
            GameTerminal::Finished { outcome } => Some(outcome),
            GameTerminal::Aborted { .. } => None,
        }
    }

    pub fn error(&self) -> Option<&str> {
        match self {
            GameTerminal::Finished { .. } => None,
            GameTerminal::Aborted { error } => Some(error),
        }
    }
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
    /// `None` while the game is running; set exactly once when it concludes.
    pub terminal: Option<GameTerminal>,
    pub round: u32,
    pub turn: u32,
    pub phase: String,
    pub step: Option<String>,
    pub active_seat: Option<SeatId>,
    pub priority_seat: Option<SeatId>,
    pub pending_seat: Option<SeatId>,
    pub seats: Vec<SeatMetadata>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl GameMetadata {
    pub fn status(&self) -> GameStatus {
        match &self.terminal {
            None => GameStatus::Running,
            Some(terminal) => terminal.status(),
        }
    }

    pub fn is_terminal(&self) -> bool { self.terminal.is_some() }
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
    fn turn_position_reports_rounds_and_turns_within_rotation() {
        assert_eq!(turn_position(0, 4), TurnPosition { round: 0, turn: 0 });
        assert_eq!(turn_position(1, 4), TurnPosition { round: 1, turn: 1 });
        assert_eq!(turn_position(4, 4), TurnPosition { round: 1, turn: 4 });
        assert_eq!(turn_position(10, 4), TurnPosition { round: 3, turn: 2 });
        assert_eq!(turn_position(11, 4), TurnPosition { round: 3, turn: 3 });
        assert_eq!(turn_position(6, 2), TurnPosition { round: 3, turn: 2 });
    }

    #[test]
    fn is_terminal_only_for_finished_and_aborted() {
        assert!(!GameStatus::Running.is_terminal());
        assert!(GameStatus::Finished.is_terminal());
        assert!(GameStatus::Aborted.is_terminal());
        let finished = GameTerminal::Finished {
            outcome: GameOutcome::Draw {
                reason: "draw".to_owned(),
            },
        };
        assert_eq!(finished.status(), GameStatus::Finished);
        assert!(finished.outcome().is_some());
        assert_eq!(finished.error(), None);
        let aborted = GameTerminal::Aborted {
            error: "boom".to_owned(),
        };
        assert_eq!(aborted.status(), GameStatus::Aborted);
        assert_eq!(aborted.outcome(), None);
        assert_eq!(aborted.error(), Some("boom"));
    }
}
