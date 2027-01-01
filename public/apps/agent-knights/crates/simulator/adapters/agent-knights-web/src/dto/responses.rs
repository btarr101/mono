use agent_knights_game::{PlaybackFrame, PlaybackPhase, PlaybackState, PlaybackStatus, PlaybackTrack};
use agent_knights_wire::{
    CreateStatusResponse, GameMessageDto, GameMetadataDto, GameSetupSummaryDto, SeatAgentSettingsDto, TableTalkModeDto,
};
use chrono::{DateTime, Utc};
use serde::Serialize;

/// Web-only response shapes. Everything transport-neutral lives in
/// `agent-knights-wire` and is re-exported from `dto`.
#[derive(Clone, Copy, Serialize)]
pub struct SeatLifeDto {
    pub seat: usize,
    pub life: i32,
}

#[derive(Serialize)]
pub struct HandoffResponse {
    pub game_id: String,
    pub seat_tokens: Vec<String>,
    pub seat_handles: Vec<String>,
}

#[derive(Serialize)]
pub struct AuthMeResponse {
    pub admin: bool,
    pub username: Option<String>,
}

#[derive(Serialize)]
pub struct AdminTtsSettingsDto {
    pub enabled: bool,
    pub available: bool,
    pub speed: f32,
    pub instructions: String,
    pub default_speed: f32,
    pub default_instructions: String,
}

#[derive(Serialize)]
pub struct AdminGameSettingsDto {
    pub table_talk: TableTalkModeDto,
    pub message_timeout_ms: i64,
    pub action_timeout_ms: i64,
    pub tts: AdminTtsSettingsDto,
    pub agents_available: bool,
    pub seat_agents: Vec<SeatAgentSettingsDto>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackStateDto {
    Building,
    Ready,
    Failed,
}

impl From<PlaybackState> for PlaybackStateDto {
    fn from(state: PlaybackState) -> Self {
        match state {
            PlaybackState::Building => PlaybackStateDto::Building,
            PlaybackState::Ready => PlaybackStateDto::Ready,
            PlaybackState::Failed => PlaybackStateDto::Failed,
        }
    }
}

fn playback_phase_label(phase: PlaybackPhase) -> &'static str {
    match phase {
        PlaybackPhase::LoadingActionLog => "loading_action_log",
        PlaybackPhase::PreparingSetup => "preparing_setup",
        PlaybackPhase::Replaying => "replaying",
        PlaybackPhase::Ready => "ready",
        PlaybackPhase::Failed => "failed",
    }
}

#[derive(Serialize)]
pub struct PlaybackFrameDto {
    pub index: usize,
    pub at: DateTime<Utc>,
    pub label: String,
    pub round: u32,
    pub turn: u32,
    pub phase: String,
    pub active_seat: Option<usize>,
}

impl From<&PlaybackFrame> for PlaybackFrameDto {
    fn from(frame: &PlaybackFrame) -> Self {
        Self {
            index: frame.index,
            at: frame.at,
            label: frame.label.clone(),
            round: frame.round,
            turn: frame.turn,
            phase: frame.phase.clone(),
            active_seat: frame.active_seat.map(|seat| seat.index()),
        }
    }
}

#[derive(Serialize)]
pub struct PlaybackTrackDto {
    pub game_id: String,
    pub total_actions: u32,
    pub duration_ms: i64,
    pub frames: Vec<PlaybackFrameDto>,
    pub messages: Vec<GameMessageDto>,
}

impl From<&PlaybackTrack> for PlaybackTrackDto {
    fn from(track: &PlaybackTrack) -> Self {
        Self {
            game_id: track.game_id.to_string(),
            total_actions: track.total_actions,
            duration_ms: track.duration_ms,
            frames: track.frames.iter().map(PlaybackFrameDto::from).collect(),
            messages: track.messages.iter().map(GameMessageDto::from).collect(),
        }
    }
}

#[derive(Serialize)]
pub struct PlaybackStatusDto {
    pub game_id: String,
    pub state: PlaybackStateDto,
    pub phase: &'static str,
    pub replayed_actions: u32,
    pub total_actions: u32,
    pub progress_percent: u8,
    pub message: Option<String>,
    pub updated_at: DateTime<Utc>,
    pub track: Option<PlaybackTrackDto>,
}

impl From<&PlaybackStatus> for PlaybackStatusDto {
    fn from(status: &PlaybackStatus) -> Self {
        Self {
            game_id: status.game_id.to_string(),
            state: PlaybackStateDto::from(status.state),
            phase: playback_phase_label(status.phase),
            replayed_actions: status.replayed_actions,
            total_actions: status.total_actions,
            progress_percent: status.progress_percent,
            message: status.message.clone(),
            updated_at: status.updated_at,
            track: status.track.as_deref().map(PlaybackTrackDto::from),
        }
    }
}

#[derive(Serialize)]
pub struct GameDetailDto {
    #[serde(flatten)]
    pub metadata: GameMetadataDto,
    pub live: bool,
    pub seat_lives: Option<Vec<SeatLifeDto>>,
    pub setup: Option<GameSetupSummaryDto>,
}

#[derive(Serialize)]
pub struct GameListEntryDto {
    #[serde(flatten)]
    pub metadata: GameMetadataDto,
    /// True when the game is loaded in memory and live-watchable; persisted
    /// games that are not live can be resumed by an admin.
    pub live: bool,
    pub seat_lives: Option<Vec<SeatLifeDto>>,
}

#[derive(Serialize)]
pub struct GameListPageResponse {
    pub games: Vec<GameListEntryDto>,
    /// In-progress creation jobs, populated on the first page only so the UI
    /// can list them with loading percent before the game has metadata to show.
    pub creating: Vec<CreateStatusResponse>,
    pub total: usize,
    pub next_offset: Option<usize>,
}
