use std::fmt::{self, Debug, Formatter};

use agent_knights_core::GameId;
use chrono::{DateTime, Utc};

use crate::{
    CreatedGame,
    job::{Job, JobState},
};

const READY_PERCENT: u8 = 100;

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

impl ResumeStatus {
    pub fn ready(game_id: GameId, created: CreatedGame, total_actions: u32) -> Self {
        Self {
            game_id,
            state: ResumeState::Ready,
            phase: ResumePhase::Ready,
            replayed_actions: total_actions,
            total_actions,
            progress_percent: READY_PERCENT,
            message: None,
            updated_at: Utc::now(),
            created: Some(created),
        }
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResumeProgress {
    PreparingSetup { total_actions: u32 },
    LoadingActionLog { total_actions: u32 },
    Replaying { replayed_actions: u32, total_actions: u32 },
}

impl ResumeProgress {
    pub fn phase(self) -> ResumePhase {
        match self {
            ResumeProgress::PreparingSetup { .. } => ResumePhase::PreparingSetup,
            ResumeProgress::LoadingActionLog { .. } => ResumePhase::LoadingActionLog,
            ResumeProgress::Replaying { .. } => ResumePhase::Replaying,
        }
    }

    pub fn replayed_actions(self) -> u32 {
        match self {
            ResumeProgress::PreparingSetup { .. } | ResumeProgress::LoadingActionLog { .. } => 0,
            ResumeProgress::Replaying { replayed_actions, .. } => replayed_actions,
        }
    }

    pub fn total_actions(self) -> u32 {
        match self {
            ResumeProgress::PreparingSetup { total_actions }
            | ResumeProgress::LoadingActionLog { total_actions }
            | ResumeProgress::Replaying { total_actions, .. } => total_actions,
        }
    }

    pub fn percent(self) -> u8 {
        let total_actions = self.total_actions();
        if total_actions == 0 {
            return 0;
        }
        let replayed_actions = self.replayed_actions();
        let percent = u64::from(replayed_actions) * u64::from(READY_PERCENT) / u64::from(total_actions);
        u8::try_from(percent.min(u64::from(READY_PERCENT))).unwrap_or(READY_PERCENT)
    }
}

struct ResumeReady {
    created: CreatedGame,
    total_actions: u32,
}

pub struct ResumeJob {
    job: Job<ResumeProgress, ResumeReady>,
}

impl ResumeJob {
    pub fn new(game_id: GameId) -> Self {
        Self {
            job: Job::new(game_id, ResumeProgress::PreparingSetup { total_actions: 0 }),
        }
    }

    pub fn set_loading_action_log(&self) {
        self.job.update_progress(|progress| ResumeProgress::LoadingActionLog {
            total_actions: progress.total_actions(),
        });
    }

    pub fn set_preparing_setup(&self, total_actions: u32) {
        self.job.update_progress(|_| ResumeProgress::PreparingSetup { total_actions });
    }

    pub fn set_replaying(&self, total_actions: u32) {
        self.job.update_progress(|_| ResumeProgress::Replaying {
            replayed_actions: 0,
            total_actions,
        });
    }

    pub fn set_replayed_progress(&self, replayed_actions: usize, total_actions: usize) {
        let replayed_actions = u32::try_from(replayed_actions).unwrap_or(u32::MAX);
        let total_actions = u32::try_from(total_actions).unwrap_or(u32::MAX);
        self.job.update_progress(|_| ResumeProgress::Replaying {
            replayed_actions,
            total_actions,
        });
    }

    pub fn mark_ready(&self, created: CreatedGame, total_actions: u32) -> bool {
        self.job.mark_ready(ResumeReady { created, total_actions })
    }

    pub fn mark_failed(&self, message: String) -> bool { self.job.mark_failed(message) }

    pub fn updated_at(&self) -> DateTime<Utc> { self.job.updated_at() }

    pub fn is_finished(&self) -> bool { self.job.is_finished() }

    pub fn snapshot(&self) -> ResumeStatus {
        let game_id = self.job.game_id();
        self.job.with_state(|state, updated_at| match state {
            JobState::InProgress(progress) => in_progress_status(game_id, *progress, None, updated_at),
            JobState::Ready(ready) => ResumeStatus {
                game_id,
                state: ResumeState::Ready,
                phase: ResumePhase::Ready,
                replayed_actions: ready.total_actions,
                total_actions: ready.total_actions,
                progress_percent: READY_PERCENT,
                message: None,
                updated_at,
                created: Some(ready.created.clone()),
            },
            JobState::Failed { message, last_progress } => {
                in_progress_status(game_id, *last_progress, Some(message.clone()), updated_at)
            }
        })
    }
}

fn in_progress_status(
    game_id: GameId,
    progress: ResumeProgress,
    message: Option<String>,
    updated_at: DateTime<Utc>,
) -> ResumeStatus {
    let state = match &message {
        Some(_) => ResumeState::Failed,
        None => ResumeState::Resuming,
    };
    let phase = match &message {
        Some(_) => ResumePhase::Failed,
        None => progress.phase(),
    };
    ResumeStatus {
        game_id,
        state,
        phase,
        replayed_actions: progress.replayed_actions(),
        total_actions: progress.total_actions(),
        progress_percent: progress.percent(),
        message,
        updated_at,
        created: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_tracks_replayed_actions_and_survives_failure() {
        let job = ResumeJob::new(GameId::new());
        assert_eq!(job.snapshot().progress_percent, 0);

        job.set_loading_action_log();
        assert_eq!(job.snapshot().phase, ResumePhase::LoadingActionLog);

        job.set_preparing_setup(4);
        job.set_replaying(4);
        job.set_replayed_progress(1, 4);
        let snapshot = job.snapshot();
        assert_eq!(snapshot.phase, ResumePhase::Replaying);
        assert_eq!(snapshot.replayed_actions, 1);
        assert_eq!(snapshot.total_actions, 4);
        assert_eq!(snapshot.progress_percent, 25);

        assert!(job.mark_failed("diverged".to_owned()));
        let failed = job.snapshot();
        assert_eq!(failed.state, ResumeState::Failed);
        assert_eq!(failed.phase, ResumePhase::Failed);
        assert_eq!(failed.replayed_actions, 1);
        assert_eq!(failed.total_actions, 4);
        assert_eq!(failed.progress_percent, 25);
        assert_eq!(failed.message.as_deref(), Some("diverged"));
    }
}
