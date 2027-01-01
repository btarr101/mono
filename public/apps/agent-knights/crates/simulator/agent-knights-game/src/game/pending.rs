use agent_knights_core::{CoreError, GameActionId, PendingGameAction, SeatId};
use agent_knights_mtg::EngineDecisionResponder;
use chrono::{DateTime, Duration, Utc};

use crate::error::GameResult;

pub enum ActionDeadline {
    Active(DateTime<Utc>),
    Paused(Duration),
}

pub struct ActionTimer {
    pub action_id: GameActionId,
    pub seat: SeatId,
    pub generation: u64,
    pub expires_at: DateTime<Utc>,
}

pub struct PendingActionState {
    action: PendingGameAction,
    responder: EngineDecisionResponder,
    deadline: Option<ActionDeadline>,
    generation: u64,
}

impl PendingActionState {
    pub fn new(action: PendingGameAction, responder: EngineDecisionResponder, deadline: Option<ActionDeadline>) -> Self {
        let mut action = action;
        // `expires_at` is a projection of the deadline, not stored state.
        action.expires_at = None;
        Self {
            action,
            responder,
            deadline,
            generation: 1,
        }
    }

    pub fn action(&self) -> &PendingGameAction { &self.action }

    pub fn seat(&self) -> SeatId { self.action.seat }

    pub fn responder(&self) -> EngineDecisionResponder { self.responder.clone() }

    pub fn expires_at(&self) -> Option<DateTime<Utc>> {
        match self.deadline {
            Some(ActionDeadline::Active(expires_at)) => Some(expires_at),
            Some(ActionDeadline::Paused(_)) | None => None,
        }
    }

    pub fn view(&self) -> PendingGameAction {
        let mut action = self.action.clone();
        action.expires_at = self.expires_at();
        action
    }

    pub fn verify(&self, seat: SeatId, action_id: GameActionId) -> GameResult<()> {
        if self.action.action_id != action_id {
            return Err(CoreError::StaleGameAction(action_id).into());
        }
        if self.action.seat != seat {
            return Err(CoreError::PendingPlayerMismatch {
                expected: self.action.seat,
                actual: seat,
            }
            .into());
        }
        Ok(())
    }

    pub fn timer(&self) -> Option<ActionTimer> {
        let expires_at = self.expires_at()?;
        Some(ActionTimer {
            action_id: self.action.action_id,
            seat: self.action.seat,
            generation: self.generation,
            expires_at,
        })
    }

    pub fn matches_timer(&self, timer: &ActionTimer) -> bool {
        self.action.action_id == timer.action_id
            && self.action.seat == timer.seat
            && self.generation == timer.generation
            && self.expires_at() == Some(timer.expires_at)
    }

    pub fn pause(&mut self, now: DateTime<Utc>) -> bool {
        let remaining = match self.deadline {
            Some(ActionDeadline::Active(expires_at)) => (expires_at - now).max(Duration::zero()),
            Some(ActionDeadline::Paused(_)) | None => return false,
        };
        self.deadline = Some(ActionDeadline::Paused(remaining));
        self.generation += 1;
        true
    }

    pub fn resume(&mut self, now: DateTime<Utc>) -> Option<ActionTimer> {
        let expires_at = match self.deadline {
            Some(ActionDeadline::Paused(remaining)) => {
                self.generation += 1;
                now + remaining
            }
            Some(ActionDeadline::Active(expires_at)) => expires_at,
            None => return None,
        };
        self.deadline = Some(ActionDeadline::Active(expires_at));
        Some(ActionTimer {
            action_id: self.action.action_id,
            seat: self.action.seat,
            generation: self.generation,
            expires_at,
        })
    }
}
