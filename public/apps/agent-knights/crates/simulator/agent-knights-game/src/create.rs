use std::fmt::{self, Debug, Formatter};

use agent_knights_core::GameId;
use agent_knights_mtg::SetupProgress;
use chrono::{DateTime, Utc};
use parking_lot::Mutex;

use crate::CreatedGame;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateState {
    Creating,
    Ready,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreatePhase {
    ResolvingDecks,
    LoadingCards,
    ValidatingDecks,
    StartingEngine,
    Ready,
    Failed,
}

#[derive(Clone)]
pub struct CreateStatus {
    pub game_id: GameId,
    pub state: CreateState,
    pub phase: CreatePhase,
    pub progress_percent: u8,
    pub message: Option<String>,
    pub updated_at: DateTime<Utc>,
    pub created: Option<CreatedGame>,
}

impl Debug for CreateStatus {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("CreateStatus")
            .field("game_id", &self.game_id)
            .field("state", &self.state)
            .field("phase", &self.phase)
            .field("progress_percent", &self.progress_percent)
            .field("message", &self.message)
            .field("updated_at", &self.updated_at)
            .field("ready", &self.created.is_some())
            .finish()
    }
}

pub(crate) struct CreateJob {
    state: Mutex<CreateJobState>,
}

struct CreateJobState {
    game_id: GameId,
    state: CreateState,
    phase: CreatePhase,
    progress_percent: u8,
    message: Option<String>,
    updated_at: DateTime<Utc>,
    created: Option<CreatedGame>,
}

impl CreateJob {
    pub(crate) fn new(game_id: GameId) -> Self {
        Self {
            state: Mutex::new(CreateJobState {
                game_id,
                state: CreateState::Creating,
                phase: CreatePhase::ResolvingDecks,
                progress_percent: 0,
                message: None,
                updated_at: Utc::now(),
                created: None,
            }),
        }
    }

    pub(crate) fn apply_setup_progress(&self, progress: SetupProgress) {
        let mut state = self.state.lock();
        state.updated_at = Utc::now();
        match progress {
            SetupProgress::ResolvingDecks { completed, total } => {
                state.phase = CreatePhase::ResolvingDecks;
                state.progress_percent = staged_percent(completed, total, 0, 25);
            }
            SetupProgress::LoadingCards => {
                state.phase = CreatePhase::LoadingCards;
                state.progress_percent = 30;
            }
            SetupProgress::ValidatingDecks { completed, total } => {
                state.phase = CreatePhase::ValidatingDecks;
                state.progress_percent = staged_percent(completed, total, 55, 30);
            }
        }
    }

    pub(crate) fn set_starting_engine(&self) {
        let mut state = self.state.lock();
        state.phase = CreatePhase::StartingEngine;
        state.progress_percent = 90;
        state.updated_at = Utc::now();
    }

    pub(crate) fn mark_ready(&self, created: CreatedGame) {
        let mut state = self.state.lock();
        state.state = CreateState::Ready;
        state.phase = CreatePhase::Ready;
        state.progress_percent = 100;
        state.message = None;
        state.updated_at = Utc::now();
        state.created = Some(created);
    }

    pub(crate) fn mark_failed(&self, message: String) {
        let mut state = self.state.lock();
        state.state = CreateState::Failed;
        state.phase = CreatePhase::Failed;
        state.message = Some(message);
        state.updated_at = Utc::now();
    }

    pub(crate) fn snapshot(&self) -> CreateStatus {
        let state = self.state.lock();
        CreateStatus {
            game_id: state.game_id,
            state: state.state,
            phase: state.phase,
            progress_percent: state.progress_percent,
            message: state.message.clone(),
            updated_at: state.updated_at,
            created: state.created.clone(),
        }
    }
}

fn staged_percent(completed: usize, total: usize, start: u8, span: u8) -> u8 {
    if total == 0 {
        return start;
    }
    let ratio = u64::try_from(completed.min(total)).unwrap_or(0) * u64::from(span);
    let offset = u8::try_from(ratio / u64::try_from(total).unwrap_or(1)).unwrap_or(0);
    start.saturating_add(offset)
}
