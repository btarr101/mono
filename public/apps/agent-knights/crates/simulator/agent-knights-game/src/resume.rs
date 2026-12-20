use std::fmt::{self, Debug, Formatter};

use agent_knights_core::GameId;
use chrono::{DateTime, Utc};
use parking_lot::Mutex;

use crate::CreatedGame;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResumeState {
    Resuming,
    Ready,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResumePhase {
    PreparingSetup,
    LoadingActionLog,
    Replaying,
    Ready,
    Failed,
}

#[derive(Clone)]
pub struct ResumeStatus {
    pub game_id: GameId,
    pub state: ResumeState,
    pub phase: ResumePhase,
    pub replayed_actions: u32,
    pub total_actions: u32,
    pub progress_percent: u8,
    pub message: Option<String>,
    pub updated_at: DateTime<Utc>,
    pub created: Option<CreatedGame>,
}

impl Debug for ResumeStatus {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResumeStatus")
            .field("game_id", &self.game_id)
            .field("state", &self.state)
            .field("phase", &self.phase)
            .field("replayed_actions", &self.replayed_actions)
            .field("total_actions", &self.total_actions)
            .field("progress_percent", &self.progress_percent)
            .field("message", &self.message)
            .field("updated_at", &self.updated_at)
            .field("ready", &self.created.is_some())
            .finish()
    }
}

pub(crate) struct ResumeJob {
    state: Mutex<ResumeJobState>,
}

struct ResumeJobState {
    game_id: GameId,
    state: ResumeState,
    phase: ResumePhase,
    replayed_actions: u32,
    total_actions: u32,
    message: Option<String>,
    updated_at: DateTime<Utc>,
    created: Option<CreatedGame>,
}

impl ResumeJob {
    pub(crate) fn new(game_id: GameId) -> Self {
        Self {
            state: Mutex::new(ResumeJobState {
                game_id,
                state: ResumeState::Resuming,
                phase: ResumePhase::PreparingSetup,
                replayed_actions: 0,
                total_actions: 0,
                message: None,
                updated_at: Utc::now(),
                created: None,
            }),
        }
    }

    pub(crate) fn set_phase(&self, phase: ResumePhase, total_actions: Option<u32>) {
        let mut state = self.state.lock();
        state.phase = phase;
        if let Some(total_actions) = total_actions {
            state.total_actions = total_actions;
        }
        state.updated_at = Utc::now();
    }

    pub(crate) fn set_progress(&self, replayed_actions: usize, total_actions: usize) {
        let mut state = self.state.lock();
        state.phase = ResumePhase::Replaying;
        state.replayed_actions = u32::try_from(replayed_actions).unwrap_or(u32::MAX);
        state.total_actions = u32::try_from(total_actions).unwrap_or(u32::MAX);
        state.updated_at = Utc::now();
    }

    pub(crate) fn mark_ready(&self, created: CreatedGame, total_actions: u32) {
        let mut state = self.state.lock();
        state.state = ResumeState::Ready;
        state.phase = ResumePhase::Ready;
        state.total_actions = total_actions;
        state.replayed_actions = total_actions;
        state.message = None;
        state.updated_at = Utc::now();
        state.created = Some(created);
    }

    pub(crate) fn mark_failed(&self, message: String) {
        let mut state = self.state.lock();
        state.state = ResumeState::Failed;
        state.phase = ResumePhase::Failed;
        state.message = Some(message);
        state.updated_at = Utc::now();
    }

    pub(crate) fn snapshot(&self) -> ResumeStatus {
        let state = self.state.lock();
        let progress_percent = match state.state {
            ResumeState::Ready => 100,
            ResumeState::Resuming | ResumeState::Failed if state.total_actions > 0 => {
                let percent = u64::from(state.replayed_actions) * 100 / u64::from(state.total_actions);
                u8::try_from(percent.min(100)).unwrap_or(100)
            }
            ResumeState::Resuming | ResumeState::Failed => 0,
        };
        ResumeStatus {
            game_id: state.game_id,
            state: state.state,
            phase: state.phase,
            replayed_actions: state.replayed_actions,
            total_actions: state.total_actions,
            progress_percent,
            message: state.message.clone(),
            updated_at: state.updated_at,
            created: state.created.clone(),
        }
    }
}
