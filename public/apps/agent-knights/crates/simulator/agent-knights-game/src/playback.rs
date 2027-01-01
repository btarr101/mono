use std::{
    fmt::{self, Debug, Formatter},
    sync::Arc,
};

use agent_knights_core::{
    CommittedGameAction, GameActionPayload, GameId, GameMessage, GameMetadata, GameStatus, PublicGameState, SeatId,
};
use agent_knights_mtg::EngineSnapshot;
use chrono::{DateTime, Duration, Utc};

use crate::{
    job::{Job, JobState},
    state_view::public_state,
};

const READY_PERCENT: u8 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    Building,
    Ready,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackPhase {
    LoadingActionLog,
    PreparingSetup,
    Replaying,
    Ready,
    Failed,
}

/// One point on a game's playback track: the public table state at a moment
/// when a seat was asked to act (or the game's final state).
#[derive(Clone)]
pub struct PlaybackFrame {
    pub index: usize,
    pub at: DateTime<Utc>,
    pub label: String,
    pub round: u32,
    pub turn: u32,
    pub phase: String,
    pub active_seat: Option<SeatId>,
    pub state: PublicGameState,
}

/// Complete, scrubbable record of a game reconstructed from its persistent
/// action log. Frames are ordered oldest first; `at` is the recorded wall-clock
/// time of the action that produced the frame.
#[derive(Clone)]
pub struct PlaybackTrack {
    pub game_id: GameId,
    pub total_actions: u32,
    pub duration_ms: i64,
    pub frames: Vec<PlaybackFrame>,
    pub messages: Vec<GameMessage>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaybackProgress {
    pub phase: PlaybackPhase,
    pub replayed_actions: u32,
    pub total_actions: u32,
}

impl PlaybackProgress {
    pub fn new() -> Self {
        Self {
            phase: PlaybackPhase::PreparingSetup,
            replayed_actions: 0,
            total_actions: 0,
        }
    }

    pub fn percent(self) -> u8 {
        if self.total_actions == 0 {
            return match self.phase {
                PlaybackPhase::Ready => READY_PERCENT,
                _ => 0,
            };
        }
        let percent = u64::from(self.replayed_actions) * u64::from(READY_PERCENT) / u64::from(self.total_actions);
        u8::try_from(percent.min(u64::from(READY_PERCENT))).unwrap_or(READY_PERCENT)
    }
}

#[derive(Clone)]
pub struct PlaybackStatus {
    pub game_id: GameId,
    pub state: PlaybackState,
    pub phase: PlaybackPhase,
    pub replayed_actions: u32,
    pub total_actions: u32,
    pub progress_percent: u8,
    pub message: Option<String>,
    pub updated_at: DateTime<Utc>,
    pub track: Option<Arc<PlaybackTrack>>,
}

impl PlaybackStatus {
    /// Ready status for a track served directly from a live game's recorded
    /// frames (no replay job required).
    pub fn ready(game_id: GameId, track: Arc<PlaybackTrack>) -> Self {
        Self {
            game_id,
            state: PlaybackState::Ready,
            phase: PlaybackPhase::Ready,
            replayed_actions: track.total_actions,
            total_actions: track.total_actions,
            progress_percent: READY_PERCENT,
            message: None,
            updated_at: Utc::now(),
            track: Some(track),
        }
    }
}

impl Debug for PlaybackStatus {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlaybackStatus")
            .field("game_id", &self.game_id)
            .field("state", &self.state)
            .field("phase", &self.phase)
            .field("replayed_actions", &self.replayed_actions)
            .field("total_actions", &self.total_actions)
            .field("progress_percent", &self.progress_percent)
            .field("message", &self.message)
            .field("updated_at", &self.updated_at)
            .field("ready", &self.track.is_some())
            .finish()
    }
}

pub struct PlaybackJob {
    job: Job<PlaybackProgress, Arc<PlaybackTrack>>,
}

impl PlaybackJob {
    pub fn new(game_id: GameId) -> Self {
        Self {
            job: Job::new(game_id, PlaybackProgress::new()),
        }
    }

    pub fn set_loading_action_log(&self) {
        self.job.update_progress(|progress| PlaybackProgress {
            phase: PlaybackPhase::LoadingActionLog,
            replayed_actions: 0,
            total_actions: progress.total_actions,
        });
    }

    pub fn set_preparing_setup(&self, total_actions: u32) {
        self.job.update_progress(|_| PlaybackProgress {
            phase: PlaybackPhase::PreparingSetup,
            replayed_actions: 0,
            total_actions,
        });
    }

    pub fn set_replaying(&self, total_actions: u32) {
        self.job.update_progress(|_| PlaybackProgress {
            phase: PlaybackPhase::Replaying,
            replayed_actions: 0,
            total_actions,
        });
    }

    pub fn set_replayed_progress(&self, replayed_actions: usize, total_actions: usize) {
        let replayed_actions = u32::try_from(replayed_actions).unwrap_or(u32::MAX);
        let total_actions = u32::try_from(total_actions).unwrap_or(u32::MAX);
        self.job.update_progress(|_| PlaybackProgress {
            phase: PlaybackPhase::Replaying,
            replayed_actions,
            total_actions,
        });
    }

    pub fn mark_ready(&self, track: Arc<PlaybackTrack>) -> bool {
        // Reflect readiness in the retained progress so a status read after
        // completion still reports the right phase/percentage.
        self.job.set_progress(PlaybackProgress {
            phase: PlaybackPhase::Ready,
            replayed_actions: track.total_actions,
            total_actions: track.total_actions,
        });
        self.job.mark_ready(track)
    }

    pub fn mark_failed(&self, message: String) -> bool { self.job.mark_failed(message) }

    pub fn updated_at(&self) -> DateTime<Utc> { self.job.updated_at() }

    pub fn is_finished(&self) -> bool { self.job.is_finished() }

    pub fn snapshot(&self) -> PlaybackStatus {
        let game_id = self.job.game_id();
        self.job.with_state(|state, updated_at| match state {
            JobState::InProgress(progress) => PlaybackStatus {
                game_id,
                state: PlaybackState::Building,
                phase: progress.phase,
                replayed_actions: progress.replayed_actions,
                total_actions: progress.total_actions,
                progress_percent: progress.percent(),
                message: None,
                updated_at,
                track: None,
            },
            JobState::Ready(track) => PlaybackStatus {
                game_id,
                state: PlaybackState::Ready,
                phase: PlaybackPhase::Ready,
                replayed_actions: track.total_actions,
                total_actions: track.total_actions,
                progress_percent: READY_PERCENT,
                message: None,
                updated_at,
                track: Some(track.clone()),
            },
            JobState::Failed { message, last_progress } => PlaybackStatus {
                game_id,
                state: PlaybackState::Failed,
                phase: PlaybackPhase::Failed,
                replayed_actions: last_progress.replayed_actions,
                total_actions: last_progress.total_actions,
                progress_percent: last_progress.percent(),
                message: Some(message.clone()),
                updated_at,
                track: None,
            },
        })
    }
}

/// Build one frame from an engine snapshot (live recording or replay).
pub fn frame_from_snapshot(
    game_id: GameId,
    index: usize,
    at: DateTime<Utc>,
    label: String,
    status: GameStatus,
    snapshot: &EngineSnapshot,
) -> PlaybackFrame {
    let state = public_state(game_id, status, snapshot);
    let round = state.round;
    let turn = state.turn;
    let phase = state.phase.clone();
    let active_seat = state.active_seat;
    PlaybackFrame {
        index,
        at,
        label,
        round,
        turn,
        phase,
        active_seat,
        state,
    }
}

/// Assemble a track from already-ordered frames.
pub fn track_from_frames(
    game_id: GameId,
    frames: Vec<PlaybackFrame>,
    messages: Vec<GameMessage>,
    total_actions: u32,
) -> PlaybackTrack {
    let duration_ms = match (frames.first(), frames.last()) {
        (Some(first), Some(last)) => (last.at - first.at).num_milliseconds().max(0),
        _ => 0,
    };
    PlaybackTrack {
        game_id,
        total_actions,
        duration_ms,
        frames,
        messages,
    }
}

/// Turn replayed snapshots plus the final engine snapshot into a playback
/// track. `snapshots` maps a replay decision index to the state *before* the
/// recorded action at that index.
pub fn build_track(
    game_id: GameId,
    metadata: &GameMetadata,
    actions: &[CommittedGameAction],
    mut snapshots: Vec<(usize, EngineSnapshot)>,
    final_snapshot: Option<EngineSnapshot>,
    messages: Vec<GameMessage>,
) -> PlaybackTrack {
    snapshots.sort_by_key(|(index, _)| *index);
    let mut frames: Vec<PlaybackFrame> = Vec::new();
    let mut previous_at: Option<DateTime<Utc>> = None;

    for (index, snapshot) in snapshots {
        if index == 0 {
            push_frame(
                &mut frames,
                &mut previous_at,
                game_id,
                0,
                metadata.created_at,
                "Game start".to_owned(),
                &snapshot,
                GameStatus::Running,
            );
            continue;
        }
        let action_index = index - 1;
        let at = actions
            .get(action_index)
            .map(|action| action.committed_at)
            .unwrap_or(metadata.created_at);
        let label = actions
            .get(action_index)
            .map(|action| action_label(action, metadata))
            .unwrap_or_else(|| format!("Move {}", index));
        push_frame(
            &mut frames,
            &mut previous_at,
            game_id,
            index,
            at,
            label,
            &snapshot,
            GameStatus::Running,
        );
    }

    if let Some(snapshot) = final_snapshot {
        let terminal_status = metadata.status();
        if frames.is_empty() {
            push_frame(
                &mut frames,
                &mut previous_at,
                game_id,
                0,
                metadata.created_at,
                "Game start".to_owned(),
                &snapshot,
                terminal_status,
            );
        } else {
            let at = metadata
                .updated_at
                .max(frames.last().map(|frame| frame.at).unwrap_or(metadata.updated_at));
            let label = match terminal_status {
                GameStatus::Finished => "Game finished".to_owned(),
                GameStatus::Aborted => "Game aborted".to_owned(),
                GameStatus::Running => "Current position".to_owned(),
            };
            push_frame(
                &mut frames,
                &mut previous_at,
                game_id,
                actions.len(),
                at,
                label,
                &snapshot,
                terminal_status,
            );
        }
    }

    let total_actions = u32::try_from(actions.len()).unwrap_or(u32::MAX);
    track_from_frames(game_id, frames, messages, total_actions)
}

#[allow(clippy::too_many_arguments)]
fn push_frame(
    frames: &mut Vec<PlaybackFrame>,
    previous_at: &mut Option<DateTime<Utc>>,
    game_id: GameId,
    index: usize,
    at: DateTime<Utc>,
    label: String,
    snapshot: &EngineSnapshot,
    status: GameStatus,
) {
    let at = match *previous_at {
        Some(previous) if at <= previous => previous + Duration::milliseconds(1),
        _ => at,
    };
    *previous_at = Some(at);
    let state = public_state(game_id, status, snapshot);
    let round = state.round;
    let turn = state.turn;
    let phase = state.phase.clone();
    let active_seat = state.active_seat;
    frames.push(PlaybackFrame {
        index,
        at,
        label,
        round,
        turn,
        phase,
        active_seat,
        state,
    });
}

fn action_label(action: &CommittedGameAction, metadata: &GameMetadata) -> String {
    let player_name = metadata
        .seats
        .iter()
        .find(|seat| seat.seat == action.seat)
        .map(|seat| seat.player_name.clone())
        .unwrap_or_else(|| format!("Seat {}", action.seat.index() + 1));
    let verb = match action.payload {
        GameActionPayload::Priority { .. } | GameActionPayload::PassUntil(_) => "passed priority",
        GameActionPayload::Boolean(_) => "answered a choice",
        GameActionPayload::Number(_) => "chose a number",
        GameActionPayload::Text(_) => "entered text",
        GameActionPayload::Objects(_) => "selected objects",
        GameActionPayload::Options(_) => "chose an option",
        GameActionPayload::Targets(_) => "chose targets",
        GameActionPayload::Attackers(_) => "declared attackers",
        GameActionPayload::Blockers(_) => "declared blockers",
        GameActionPayload::Distribution(_) => "distributed damage",
        GameActionPayload::Colors(_) => "chose colors",
        GameActionPayload::Counters(_) => "allocated counters",
        GameActionPayload::Partition(_) => "partitioned objects",
        GameActionPayload::Proliferate(_) => "proliferated",
        GameActionPayload::ManaPayment(_) => "paid mana",
    };
    format!("{player_name} {verb}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_knights_core::{
        CommittedGameAction, GameActionId, GameActionPayload, GameId, GameMetadata, SeatId, SeatMetadata,
    };
    use chrono::Utc;

    fn metadata() -> GameMetadata {
        GameMetadata {
            game_id: GameId::new(),
            terminal: None,
            round: 0,
            turn: 0,
            phase: String::new(),
            step: None,
            active_seat: None,
            priority_seat: None,
            pending_seat: None,
            seats: vec![SeatMetadata {
                seat: SeatId::from_index(0),
                player_name: "Alice".to_owned(),
                deck_name: "Test".to_owned(),
                commanders: vec!["Test Commander".to_owned()],
            }],
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn progress_percent_scales_with_replayed_actions() {
        let progress = PlaybackProgress {
            phase: PlaybackPhase::Replaying,
            replayed_actions: 1,
            total_actions: 4,
        };
        assert_eq!(progress.percent(), 25);
        assert_eq!(PlaybackProgress::new().percent(), 0);
    }

    #[test]
    fn action_labels_are_human_readable() {
        let metadata = metadata();
        let action = CommittedGameAction {
            game_id: metadata.game_id,
            action_id: GameActionId::new(),
            seat: SeatId::from_index(0),
            payload: GameActionPayload::Priority { action_index: 0 },
            committed_at: Utc::now(),
            simulator_revision: None,
            priority_prompt_policy: None,
        };
        assert_eq!(action_label(&action, &metadata), "Alice passed priority");
    }

    #[test]
    fn build_track_handles_empty_frames() {
        let metadata = metadata();
        let track = build_track(metadata.game_id, &metadata, &[], Vec::new(), None, Vec::new());
        assert!(track.frames.is_empty());
        assert_eq!(track.duration_ms, 0);
    }
}
