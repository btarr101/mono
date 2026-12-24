use std::fmt::{self, Debug, Formatter};

use agent_knights_core::GameId;
use agent_knights_mtg::SetupProgress;
use chrono::{DateTime, Utc};

use crate::{
    CreatedGame,
    job::{Job, JobState},
};

const RESOLVING_DECKS_START: u8 = 0;
const RESOLVING_DECKS_SPAN: u8 = 25;
const LOADING_CARDS_PERCENT: u8 = 30;
const VALIDATING_DECKS_START: u8 = 55;
const VALIDATING_DECKS_SPAN: u8 = 30;
const STARTING_ENGINE_PERCENT: u8 = 90;
const READY_PERCENT: u8 = 100;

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

impl CreateStatus {
    pub fn ready(game_id: GameId, created: CreatedGame) -> Self {
        Self {
            game_id,
            state: CreateState::Ready,
            phase: CreatePhase::Ready,
            progress_percent: READY_PERCENT,
            message: None,
            updated_at: Utc::now(),
            created: Some(created),
        }
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateProgress {
    ResolvingDecks { completed: usize, total: usize },
    LoadingCards,
    ValidatingDecks { completed: usize, total: usize },
    StartingEngine,
}

impl CreateProgress {
    pub fn phase(self) -> CreatePhase {
        match self {
            CreateProgress::ResolvingDecks { .. } => CreatePhase::ResolvingDecks,
            CreateProgress::LoadingCards => CreatePhase::LoadingCards,
            CreateProgress::ValidatingDecks { .. } => CreatePhase::ValidatingDecks,
            CreateProgress::StartingEngine => CreatePhase::StartingEngine,
        }
    }

    pub fn percent(self) -> u8 {
        match self {
            CreateProgress::ResolvingDecks { completed, total } => {
                staged_percent(completed, total, RESOLVING_DECKS_START, RESOLVING_DECKS_SPAN)
            }
            CreateProgress::LoadingCards => LOADING_CARDS_PERCENT,
            CreateProgress::ValidatingDecks { completed, total } => {
                staged_percent(completed, total, VALIDATING_DECKS_START, VALIDATING_DECKS_SPAN)
            }
            CreateProgress::StartingEngine => STARTING_ENGINE_PERCENT,
        }
    }
}

pub struct CreateJob {
    job: Job<CreateProgress, CreatedGame>,
}

impl CreateJob {
    pub fn new(game_id: GameId) -> Self {
        Self {
            job: Job::new(game_id, CreateProgress::ResolvingDecks { completed: 0, total: 0 }),
        }
    }

    pub fn apply_setup_progress(&self, progress: SetupProgress) {
        let progress = match progress {
            SetupProgress::ResolvingDecks { completed, total } => CreateProgress::ResolvingDecks { completed, total },
            SetupProgress::LoadingCards => CreateProgress::LoadingCards,
            SetupProgress::ValidatingDecks { completed, total } => CreateProgress::ValidatingDecks { completed, total },
        };
        self.job.set_progress(progress);
    }

    pub fn set_starting_engine(&self) { self.job.set_progress(CreateProgress::StartingEngine); }

    pub fn mark_ready(&self, created: CreatedGame) -> bool { self.job.mark_ready(created) }

    pub fn mark_failed(&self, message: String) -> bool { self.job.mark_failed(message) }

    pub fn updated_at(&self) -> DateTime<Utc> { self.job.updated_at() }

    pub fn is_finished(&self) -> bool { self.job.is_finished() }

    pub fn snapshot(&self) -> CreateStatus {
        let game_id = self.job.game_id();
        self.job.with_state(|state, updated_at| match state {
            JobState::InProgress(progress) => Self::in_progress_status(game_id, *progress, updated_at),
            JobState::Ready(created) => CreateStatus {
                game_id,
                state: CreateState::Ready,
                phase: CreatePhase::Ready,
                progress_percent: READY_PERCENT,
                message: None,
                updated_at,
                created: Some(created.clone()),
            },
            JobState::Failed { message, last_progress } => CreateStatus {
                game_id,
                state: CreateState::Failed,
                phase: CreatePhase::Failed,
                progress_percent: last_progress.percent(),
                message: Some(message.clone()),
                updated_at,
                created: None,
            },
        })
    }

    /// Snapshot only while the job is still running. State and payload come
    /// from one job lock so a concurrent flip to ready/failed cannot slip
    /// through as a creating status.
    pub fn in_progress_snapshot(&self) -> Option<CreateStatus> {
        let game_id = self.job.game_id();
        self.job.with_state(|state, updated_at| match state {
            JobState::InProgress(progress) => Some(Self::in_progress_status(game_id, *progress, updated_at)),
            JobState::Ready(_) | JobState::Failed { .. } => None,
        })
    }

    fn in_progress_status(game_id: GameId, progress: CreateProgress, updated_at: DateTime<Utc>) -> CreateStatus {
        CreateStatus {
            game_id,
            state: CreateState::Creating,
            phase: progress.phase(),
            progress_percent: progress.percent(),
            message: None,
            updated_at,
            created: None,
        }
    }
}

fn staged_percent(completed: usize, total: usize, start: u8, span: u8) -> u8 {
    if total == 0 {
        return start;
    }
    let completed = u128::try_from(completed.min(total)).unwrap_or(u128::MAX);
    let total = u128::try_from(total).unwrap_or(u128::MAX);
    let offset = u8::try_from(completed.saturating_mul(u128::from(span)) / total).unwrap_or(span);
    start.saturating_add(offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_progress_snapshot_stops_after_job_finishes() {
        let job = CreateJob::new(GameId::new());
        let running = job.in_progress_snapshot().expect("in-progress snapshot");
        assert_eq!(running.state, CreateState::Creating);
        assert!(running.created.is_none());

        assert!(job.mark_failed("boom".to_owned()));
        assert!(job.in_progress_snapshot().is_none());
    }

    #[test]
    fn progress_percent_is_monotonic_across_setup_stages() {
        let job = CreateJob::new(GameId::new());
        assert_eq!(job.snapshot().phase, CreatePhase::ResolvingDecks);

        job.apply_setup_progress(SetupProgress::ResolvingDecks { completed: 1, total: 2 });
        assert_eq!(
            job.snapshot().progress_percent,
            RESOLVING_DECKS_START + RESOLVING_DECKS_SPAN / 2
        );

        job.apply_setup_progress(SetupProgress::LoadingCards);
        assert_eq!(job.snapshot().progress_percent, LOADING_CARDS_PERCENT);

        job.apply_setup_progress(SetupProgress::ValidatingDecks { completed: 2, total: 2 });
        assert_eq!(
            job.snapshot().progress_percent,
            VALIDATING_DECKS_START + VALIDATING_DECKS_SPAN
        );

        job.set_starting_engine();
        assert_eq!(job.snapshot().progress_percent, STARTING_ENGINE_PERCENT);

        assert!(job.mark_failed("no decks".to_owned()));
        let failed = job.snapshot();
        assert_eq!(failed.state, CreateState::Failed);
        assert_eq!(failed.phase, CreatePhase::Failed);
        assert_eq!(failed.progress_percent, STARTING_ENGINE_PERCENT);
        assert_eq!(failed.message.as_deref(), Some("no decks"));
        assert!(failed.created.is_none());
    }
}
