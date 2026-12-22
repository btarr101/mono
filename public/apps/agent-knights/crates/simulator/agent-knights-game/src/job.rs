use std::fmt::Debug;

use agent_knights_core::GameId;
use chrono::{DateTime, Utc};
use parking_lot::Mutex;

/// Shared background-job state used by create/resume jobs. Keeping the phase,
/// result, and failure in one enum means a job can't report `Ready` without a
/// created game or `InProgress` with a failure message.
pub struct Job<P, T> {
    game_id: GameId,
    entry: Mutex<JobEntry<P, T>>,
}

struct JobEntry<P, T> {
    state: JobState<P, T>,
    updated_at: DateTime<Utc>,
}

pub enum JobState<P, T> {
    InProgress(P),
    Ready(T),
    Failed { message: String, last_progress: P },
}

impl<P, T> Job<P, T>
where
    P: Copy,
{
    pub fn new(game_id: GameId, progress: P) -> Self {
        Self {
            game_id,
            entry: Mutex::new(JobEntry {
                state: JobState::InProgress(progress),
                updated_at: Utc::now(),
            }),
        }
    }

    pub fn game_id(&self) -> GameId { self.game_id }

    pub fn updated_at(&self) -> DateTime<Utc> { self.entry.lock().updated_at }

    pub fn is_finished(&self) -> bool {
        let entry = self.entry.lock();
        match &entry.state {
            JobState::InProgress(_) => false,
            JobState::Ready(_) | JobState::Failed { .. } => true,
        }
    }

    pub fn set_progress(&self, progress: P) {
        let mut entry = self.entry.lock();
        if let JobState::InProgress(current) = &mut entry.state {
            *current = progress;
            entry.updated_at = Utc::now();
        }
    }

    pub fn update_progress(&self, update: impl FnOnce(P) -> P) {
        let mut entry = self.entry.lock();
        if let JobState::InProgress(current) = &mut entry.state {
            *current = update(*current);
            entry.updated_at = Utc::now();
        }
    }

    pub fn mark_ready(&self, ready: T) -> bool {
        let mut entry = self.entry.lock();
        match &entry.state {
            JobState::InProgress(_) => {
                entry.state = JobState::Ready(ready);
                entry.updated_at = Utc::now();
                true
            }
            JobState::Ready(_) | JobState::Failed { .. } => false,
        }
    }

    pub fn mark_failed(&self, message: String) -> bool {
        let mut entry = self.entry.lock();
        match &entry.state {
            JobState::InProgress(progress) => {
                entry.state = JobState::Failed {
                    message,
                    last_progress: *progress,
                };
                entry.updated_at = Utc::now();
                true
            }
            JobState::Ready(_) | JobState::Failed { .. } => false,
        }
    }

    pub fn with_state<R>(&self, f: impl FnOnce(&JobState<P, T>, DateTime<Utc>) -> R) -> R {
        let entry = self.entry.lock();
        f(&entry.state, entry.updated_at)
    }
}

impl<P, T> Debug for Job<P, T>
where
    P: Debug,
    T: Debug,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let entry = self.entry.lock();
        let state = match &entry.state {
            JobState::InProgress(progress) => format!("in_progress({progress:?})"),
            JobState::Ready(_) => "ready".to_owned(),
            JobState::Failed { message, .. } => format!("failed({message})"),
        };
        f.debug_struct("Job")
            .field("game_id", &self.game_id)
            .field("state", &state)
            .field("updated_at", &entry.updated_at)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_only_moves_while_in_progress() {
        let job = Job::new(GameId::new(), 1u8);
        job.set_progress(2);
        job.update_progress(|progress| progress + 1);
        assert!(job.with_state(|state, _| match state {
            JobState::InProgress(progress) => *progress == 3,
            JobState::Ready(_) | JobState::Failed { .. } => false,
        }));

        assert!(job.mark_ready(99u32));
        job.set_progress(7);
        assert!(!job.mark_failed("late".to_owned()));
        assert!(job.with_state(|state, _| match state {
            JobState::InProgress(_) | JobState::Failed { .. } => false,
            JobState::Ready(value) => *value == 99,
        }));
    }

    #[test]
    fn failure_preserves_last_progress_and_blocks_later_transitions() {
        let job = Job::new(GameId::new(), 4u8);
        job.set_progress(5);
        assert!(job.mark_failed("boom".to_owned()));
        assert!(!job.mark_ready(1u32));
        job.set_progress(9);
        assert!(job.with_state(|state, _| match state {
            JobState::InProgress(_) | JobState::Ready(_) => false,
            JobState::Failed { message, last_progress } => message == "boom" && *last_progress == 5,
        }));
    }
}
