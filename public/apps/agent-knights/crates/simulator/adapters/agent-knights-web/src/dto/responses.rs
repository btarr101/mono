use agent_knights_wire::{CreateStatusResponse, GameMetadataDto, GameSetupSummaryDto, SeatAgentSettingsDto, TableTalkModeDto};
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
