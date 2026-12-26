use std::collections::BTreeMap;

use agent_knights_core::*;
use agent_knights_game::{CreatePhase, CreateState, CreateStatus, CreatedGame, ResumePhase, ResumeState, ResumeStatus};
use chrono::{DateTime, Utc};
use serde::{Serialize, Serializer, ser::SerializeMap};

use crate::{
    agent::{message_priority_next_step, message_priority_template, pending_action_hints, submission_template},
    requests::{NarrationSettingsDto, SeatAgentSettingsDto},
};

fn seat_index(seat: SeatId) -> usize { seat.index() }

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CreateStateDto {
    Creating,
    Ready,
    Failed,
}

impl From<CreateState> for CreateStateDto {
    fn from(state: CreateState) -> Self {
        match state {
            CreateState::Creating => CreateStateDto::Creating,
            CreateState::Ready => CreateStateDto::Ready,
            CreateState::Failed => CreateStateDto::Failed,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CreatePhaseDto {
    ResolvingDecks,
    LoadingCards,
    ValidatingDecks,
    StartingEngine,
    Ready,
    Failed,
}

impl From<CreatePhase> for CreatePhaseDto {
    fn from(phase: CreatePhase) -> Self {
        match phase {
            CreatePhase::ResolvingDecks => CreatePhaseDto::ResolvingDecks,
            CreatePhase::LoadingCards => CreatePhaseDto::LoadingCards,
            CreatePhase::ValidatingDecks => CreatePhaseDto::ValidatingDecks,
            CreatePhase::StartingEngine => CreatePhaseDto::StartingEngine,
            CreatePhase::Ready => CreatePhaseDto::Ready,
            CreatePhase::Failed => CreatePhaseDto::Failed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreTokenExposure {
    /// Web browser responses never include spectator/admin core tokens.
    Omit,
    /// MCP responses include spectator/admin tokens when ready.
    Include,
}

#[derive(Clone)]
pub struct CreatedGameReadyDto {
    pub metadata: GameMetadataDto,
    pub seat_tokens: Vec<String>,
    pub seat_handles: Vec<String>,
    pub spectator_token: Option<String>,
    pub admin_token: Option<String>,
}

impl CreatedGameReadyDto {
    fn from_created(created: &CreatedGame, exposure: CoreTokenExposure) -> Self {
        let (spectator_token, admin_token) = match exposure {
            CoreTokenExposure::Omit => (None, None),
            CoreTokenExposure::Include => (
                Some(created.spectator_token.as_str().to_owned()),
                Some(created.admin_token.as_str().to_owned()),
            ),
        };
        Self {
            metadata: GameMetadataDto::from(&created.metadata),
            seat_tokens: created.seat_tokens.iter().map(|token| token.as_str().to_owned()).collect(),
            seat_handles: created.seat_handles.iter().map(|handle| handle.as_str().to_owned()).collect(),
            spectator_token,
            admin_token,
        }
    }
}

/// Create status with one typed ready payload instead of parallel `Option`
/// fields that could disagree. Serializes the flat legacy shape.
pub struct CreateStatusResponse {
    pub game_id: String,
    pub state: CreateStateDto,
    pub phase: CreatePhaseDto,
    pub progress_percent: u8,
    pub message: Option<String>,
    pub updated_at: DateTime<Utc>,
    pub ready: Option<CreatedGameReadyDto>,
    exposure: CoreTokenExposure,
}

impl CreateStatusResponse {
    /// Browser projection: seat tokens only, never spectator/admin core tokens.
    pub fn browser(status: &CreateStatus) -> Self { Self::from_status(status, CoreTokenExposure::Omit) }

    /// MCP projection: includes spectator/admin tokens once ready.
    pub fn with_core_tokens(status: &CreateStatus) -> Self { Self::from_status(status, CoreTokenExposure::Include) }

    fn from_status(status: &CreateStatus, exposure: CoreTokenExposure) -> Self {
        let ready = match (status.state, status.created.as_ref()) {
            (CreateState::Ready, Some(created)) => Some(CreatedGameReadyDto::from_created(created, exposure)),
            _ => None,
        };
        Self {
            game_id: status.game_id.to_string(),
            state: CreateStateDto::from(status.state),
            phase: CreatePhaseDto::from(status.phase),
            progress_percent: status.progress_percent,
            message: status.message.clone(),
            updated_at: status.updated_at,
            ready,
            exposure,
        }
    }
}

impl Serialize for CreateStatusResponse {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("game_id", &self.game_id)?;
        map.serialize_entry("state", &self.state)?;
        map.serialize_entry("phase", &self.phase)?;
        map.serialize_entry("progress_percent", &self.progress_percent)?;
        map.serialize_entry("message", &self.message)?;
        map.serialize_entry("updated_at", &self.updated_at)?;
        map.serialize_entry("metadata", &self.ready.as_ref().map(|ready| &ready.metadata))?;
        map.serialize_entry("seat_tokens", &self.ready.as_ref().map(|ready| &ready.seat_tokens))?;
        map.serialize_entry("seat_handles", &self.ready.as_ref().map(|ready| &ready.seat_handles))?;
        match (self.exposure, self.ready.as_ref()) {
            (CoreTokenExposure::Include, Some(ready)) => {
                map.serialize_entry("spectator_token", &ready.spectator_token)?;
                map.serialize_entry("admin_token", &ready.admin_token)?;
            }
            (CoreTokenExposure::Omit, _) | (CoreTokenExposure::Include, None) => {}
        }
        map.end()
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResumeStateDto {
    Resuming,
    Ready,
    Failed,
}

impl From<ResumeState> for ResumeStateDto {
    fn from(state: ResumeState) -> Self {
        match state {
            ResumeState::Resuming => ResumeStateDto::Resuming,
            ResumeState::Ready => ResumeStateDto::Ready,
            ResumeState::Failed => ResumeStateDto::Failed,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResumePhaseDto {
    PreparingSetup,
    LoadingActionLog,
    Replaying,
    Ready,
    Failed,
}

impl From<ResumePhase> for ResumePhaseDto {
    fn from(phase: ResumePhase) -> Self {
        match phase {
            ResumePhase::PreparingSetup => ResumePhaseDto::PreparingSetup,
            ResumePhase::LoadingActionLog => ResumePhaseDto::LoadingActionLog,
            ResumePhase::Replaying => ResumePhaseDto::Replaying,
            ResumePhase::Ready => ResumePhaseDto::Ready,
            ResumePhase::Failed => ResumePhaseDto::Failed,
        }
    }
}

#[derive(Clone)]
pub struct ResumeReadyDto {
    pub metadata: GameMetadataDto,
    pub seat_tokens: Vec<String>,
    pub seat_handles: Vec<String>,
    pub spectator_token: String,
    pub admin_token: String,
}

impl From<&CreatedGame> for ResumeReadyDto {
    fn from(created: &CreatedGame) -> Self {
        Self {
            metadata: GameMetadataDto::from(&created.metadata),
            seat_tokens: created.seat_tokens.iter().map(|token| token.as_str().to_owned()).collect(),
            seat_handles: created.seat_handles.iter().map(|handle| handle.as_str().to_owned()).collect(),
            spectator_token: created.spectator_token.as_str().to_owned(),
            admin_token: created.admin_token.as_str().to_owned(),
        }
    }
}

pub struct ResumeStatusResponse {
    pub game_id: String,
    pub state: ResumeStateDto,
    pub phase: ResumePhaseDto,
    pub replayed_actions: u32,
    pub total_actions: u32,
    pub progress_percent: u8,
    pub message: Option<String>,
    pub updated_at: DateTime<Utc>,
    pub ready: Option<ResumeReadyDto>,
}

impl From<&ResumeStatus> for ResumeStatusResponse {
    fn from(status: &ResumeStatus) -> Self {
        let ready = match (status.state, status.created.as_ref()) {
            (ResumeState::Ready, Some(created)) => Some(ResumeReadyDto::from(created)),
            _ => None,
        };
        Self {
            game_id: status.game_id.to_string(),
            state: ResumeStateDto::from(status.state),
            phase: ResumePhaseDto::from(status.phase),
            replayed_actions: status.replayed_actions,
            total_actions: status.total_actions,
            progress_percent: status.progress_percent,
            message: status.message.clone(),
            updated_at: status.updated_at,
            ready,
        }
    }
}

impl Serialize for ResumeStatusResponse {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("game_id", &self.game_id)?;
        map.serialize_entry("state", &self.state)?;
        map.serialize_entry("phase", &self.phase)?;
        map.serialize_entry("replayed_actions", &self.replayed_actions)?;
        map.serialize_entry("total_actions", &self.total_actions)?;
        map.serialize_entry("progress_percent", &self.progress_percent)?;
        map.serialize_entry("message", &self.message)?;
        map.serialize_entry("updated_at", &self.updated_at)?;
        map.serialize_entry("metadata", &self.ready.as_ref().map(|ready| &ready.metadata))?;
        map.serialize_entry("seat_tokens", &self.ready.as_ref().map(|ready| &ready.seat_tokens))?;
        map.serialize_entry("seat_handles", &self.ready.as_ref().map(|ready| &ready.seat_handles))?;
        map.serialize_entry("spectator_token", &self.ready.as_ref().map(|ready| &ready.spectator_token))?;
        map.serialize_entry("admin_token", &self.ready.as_ref().map(|ready| &ready.admin_token))?;
        map.end()
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GameStatusDto {
    Running,
    Finished,
    Aborted,
}

impl From<GameStatus> for GameStatusDto {
    fn from(status: GameStatus) -> Self {
        match status {
            GameStatus::Running => GameStatusDto::Running,
            GameStatus::Finished => GameStatusDto::Finished,
            GameStatus::Aborted => GameStatusDto::Aborted,
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GameOutcomeDto {
    Winner { seat: usize, reason: String },
    Draw { reason: String },
}

impl From<&GameOutcome> for GameOutcomeDto {
    fn from(outcome: &GameOutcome) -> Self {
        match outcome {
            GameOutcome::Winner { seat, reason } => GameOutcomeDto::Winner {
                seat: seat_index(*seat),
                reason: reason.clone(),
            },
            GameOutcome::Draw { reason } => GameOutcomeDto::Draw { reason: reason.clone() },
        }
    }
}

#[derive(Clone, Serialize)]
pub struct SeatMetadataDto {
    pub seat: usize,
    pub player_name: String,
    pub deck_name: String,
    pub commanders: Vec<String>,
}

impl From<&SeatMetadata> for SeatMetadataDto {
    fn from(seat: &SeatMetadata) -> Self {
        Self {
            seat: seat_index(seat.seat),
            player_name: seat.player_name.clone(),
            deck_name: seat.deck_name.clone(),
            commanders: seat.commanders.clone(),
        }
    }
}

#[derive(Clone, Serialize)]
pub struct GameMetadataDto {
    pub game_id: String,
    pub status: GameStatusDto,
    pub round: u32,
    pub turn: u32,
    pub phase: String,
    pub step: Option<String>,
    pub active_seat: Option<usize>,
    pub priority_seat: Option<usize>,
    pub pending_seat: Option<usize>,
    pub seats: Vec<SeatMetadataDto>,
    pub outcome: Option<GameOutcomeDto>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<&GameMetadata> for GameMetadataDto {
    fn from(metadata: &GameMetadata) -> Self {
        let (status, outcome, error) = match &metadata.terminal {
            None => (GameStatusDto::Running, None, None),
            Some(GameTerminal::Finished { outcome }) => (GameStatusDto::Finished, Some(GameOutcomeDto::from(outcome)), None),
            Some(GameTerminal::Aborted { error }) => (GameStatusDto::Aborted, None, Some(error.clone())),
        };
        Self {
            game_id: metadata.game_id.to_string(),
            status,
            round: metadata.round,
            turn: metadata.turn,
            phase: metadata.phase.clone(),
            step: metadata.step.clone(),
            active_seat: metadata.active_seat.map(seat_index),
            priority_seat: metadata.priority_seat.map(seat_index),
            pending_seat: metadata.pending_seat.map(seat_index),
            seats: metadata.seats.iter().map(SeatMetadataDto::from).collect(),
            outcome,
            error,
            created_at: metadata.created_at,
            updated_at: metadata.updated_at,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TableTalkModeDto {
    Off,
    TurnStart,
    RoundBoundary,
    SignificantEvent,
}

impl From<TableTalkMode> for TableTalkModeDto {
    fn from(mode: TableTalkMode) -> Self {
        match mode {
            TableTalkMode::Off => TableTalkModeDto::Off,
            TableTalkMode::TurnStart => TableTalkModeDto::TurnStart,
            TableTalkMode::RoundBoundary => TableTalkModeDto::RoundBoundary,
            TableTalkMode::SignificantEvent => TableTalkModeDto::SignificantEvent,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PriorityPromptPolicyDto {
    Legacy,
    SkipEmptyStackPasses,
}

impl From<PriorityPromptPolicy> for PriorityPromptPolicyDto {
    fn from(policy: PriorityPromptPolicy) -> Self {
        match policy {
            PriorityPromptPolicy::Legacy => PriorityPromptPolicyDto::Legacy,
            PriorityPromptPolicy::SkipEmptyStackPasses => PriorityPromptPolicyDto::SkipEmptyStackPasses,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SimulatorRevisionDto {
    LegacyV1,
    SkipPolicyV1,
    AutoResolveV1,
    BoundedMenuV1,
    QaFixesV1,
    PacingV1,
    MulliganV1,
}

impl From<SimulatorRevision> for SimulatorRevisionDto {
    fn from(revision: SimulatorRevision) -> Self {
        match revision {
            SimulatorRevision::LegacyV1 => SimulatorRevisionDto::LegacyV1,
            SimulatorRevision::SkipPolicyV1 => SimulatorRevisionDto::SkipPolicyV1,
            SimulatorRevision::AutoResolveV1 => SimulatorRevisionDto::AutoResolveV1,
            SimulatorRevision::BoundedMenuV1 => SimulatorRevisionDto::BoundedMenuV1,
            SimulatorRevision::QaFixesV1 => SimulatorRevisionDto::QaFixesV1,
            SimulatorRevision::PacingV1 => SimulatorRevisionDto::PacingV1,
            SimulatorRevision::MulliganV1 => SimulatorRevisionDto::MulliganV1,
        }
    }
}

#[derive(Serialize)]
pub struct GameSetupSummaryDto {
    pub table_talk: Option<TableTalkModeDto>,
    pub tts: Option<NarrationSettingsDto>,
    pub message_timeout_ms: Option<i64>,
    pub action_timeout_ms: Option<i64>,
    pub silent_seats: Vec<usize>,
    pub deck_sources: Vec<Option<String>>,
    pub deck_names: Option<Vec<String>>,
    pub player_names: Option<Vec<String>>,
    pub base_seed: Option<u64>,
    pub max_turns: Option<u32>,
    pub priority_prompt_policy: Option<PriorityPromptPolicyDto>,
    pub simulator_revision: Option<SimulatorRevisionDto>,
    pub seat_agents: Vec<SeatAgentSettingsDto>,
}

impl From<&GameSetup> for GameSetupSummaryDto {
    fn from(setup: &GameSetup) -> Self {
        let seats = &setup.seats;
        let uniform = |field: fn(&SeatSetup) -> Option<String>| {
            (!seats.iter().all(|seat| field(seat).is_none()))
                .then(|| seats.iter().map(|seat| field(seat).unwrap_or_default()).collect())
        };
        Self {
            table_talk: setup.table_talk.map(TableTalkModeDto::from),
            tts: setup.tts.as_ref().map(NarrationSettingsDto::from),
            message_timeout_ms: setup.message_timeout.map(|timeout| timeout.num_milliseconds()),
            action_timeout_ms: setup.action_timeout.map(|timeout| timeout.num_milliseconds()),
            silent_seats: seats
                .iter()
                .enumerate()
                .filter(|(_, seat)| seat.silent)
                .map(|(index, _)| index)
                .collect(),
            deck_sources: setup.public_deck_sources(),
            deck_names: uniform(|seat| seat.deck_name.clone()),
            player_names: uniform(|seat| seat.player_name.clone()),
            base_seed: setup.base_seed,
            max_turns: setup.max_turns,
            priority_prompt_policy: setup.priority_prompt_policy.map(PriorityPromptPolicyDto::from),
            simulator_revision: setup.simulator_revision.map(SimulatorRevisionDto::from),
            seat_agents: seats.iter().map(|seat| SeatAgentSettingsDto::from(&seat.agent)).collect(),
        }
    }
}

#[derive(Serialize)]
pub struct CommittedGameActionDto {
    pub action_id: String,
    pub seat: usize,
    pub payload: serde_json::Value,
    pub committed_at: DateTime<Utc>,
    pub simulator_revision: Option<SimulatorRevisionDto>,
    pub priority_prompt_policy: Option<PriorityPromptPolicyDto>,
}

impl From<&CommittedGameAction> for CommittedGameActionDto {
    fn from(action: &CommittedGameAction) -> Self {
        Self {
            action_id: action.action_id.to_string(),
            seat: seat_index(action.seat),
            payload: serde_json::to_value(&action.payload).expect("game action payload serializes"),
            committed_at: action.committed_at,
            simulator_revision: action.simulator_revision.map(SimulatorRevisionDto::from),
            priority_prompt_policy: action.priority_prompt_policy.map(PriorityPromptPolicyDto::from),
        }
    }
}

#[derive(Serialize)]
pub struct GameArchiveDto {
    pub metadata: GameMetadataDto,
    pub setup: Option<GameSetupSummaryDto>,
    pub actions: Vec<CommittedGameActionDto>,
}

#[derive(Serialize)]
pub struct GameListPageDto<Entry> {
    pub games: Vec<Entry>,
    pub total: usize,
    pub next_offset: Option<usize>,
}

impl From<&GameListPage> for GameListPageDto<GameMetadataDto> {
    fn from(page: &GameListPage) -> Self {
        Self {
            games: page.games.iter().map(GameMetadataDto::from).collect(),
            total: page.total,
            next_offset: page.next_offset,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneKindDto {
    Battlefield,
    Stack,
    Graveyard,
    Exile,
    Command,
    Hand,
    Library,
}

impl From<ZoneKind> for ZoneKindDto {
    fn from(zone: ZoneKind) -> Self {
        match zone {
            ZoneKind::Battlefield => ZoneKindDto::Battlefield,
            ZoneKind::Stack => ZoneKindDto::Stack,
            ZoneKind::Graveyard => ZoneKindDto::Graveyard,
            ZoneKind::Exile => ZoneKindDto::Exile,
            ZoneKind::Command => ZoneKindDto::Command,
            ZoneKind::Hand => ZoneKindDto::Hand,
            ZoneKind::Library => ZoneKindDto::Library,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TargetViewDto {
    Player { seat: usize, name: String },
    Object { object_id: u64, name: String },
}

impl From<&TargetView> for TargetViewDto {
    fn from(target: &TargetView) -> Self {
        match target {
            TargetView::Player { seat, name } => TargetViewDto::Player {
                seat: seat_index(*seat),
                name: name.clone(),
            },
            TargetView::Object { object_id, name } => TargetViewDto::Object {
                object_id: object_id.raw(),
                name: name.clone(),
            },
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttackTargetViewDto {
    Player { seat: usize, name: String },
    Planeswalker { object_id: u64, name: String },
    Battle { object_id: u64, name: String },
}

impl From<&AttackTargetView> for AttackTargetViewDto {
    fn from(target: &AttackTargetView) -> Self {
        match target {
            AttackTargetView::Player { seat, name } => AttackTargetViewDto::Player {
                seat: seat_index(*seat),
                name: name.clone(),
            },
            AttackTargetView::Planeswalker { object_id, name } => AttackTargetViewDto::Planeswalker {
                object_id: object_id.raw(),
                name: name.clone(),
            },
            AttackTargetView::Battle { object_id, name } => AttackTargetViewDto::Battle {
                object_id: object_id.raw(),
                name: name.clone(),
            },
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttachmentTargetDto {
    Object { object_id: u64 },
    Player { seat: usize },
}

impl From<&AttachmentTargetView> for AttachmentTargetDto {
    fn from(target: &AttachmentTargetView) -> Self {
        match target {
            AttachmentTargetView::Object { object_id } => AttachmentTargetDto::Object {
                object_id: object_id.raw(),
            },
            AttachmentTargetView::Player { seat } => AttachmentTargetDto::Player { seat: seat.index() },
        }
    }
}

#[derive(Serialize)]
pub struct GameObjectViewDto {
    pub object_id: u64,
    pub name: String,
    pub zone: ZoneKindDto,
    pub owner: usize,
    pub controller: usize,
    pub tapped: bool,
    pub face_down: bool,
    pub is_commander: bool,
    pub mana_cost: Option<String>,
    pub type_line: String,
    pub power: Option<i32>,
    pub toughness: Option<i32>,
    pub counters: BTreeMap<String, u32>,
    pub attached_to: Option<AttachmentTargetDto>,
    pub attachments: Vec<u64>,
    pub buffs: Vec<String>,
    pub command_tax: u32,
}

impl From<&GameObjectView> for GameObjectViewDto {
    fn from(object: &GameObjectView) -> Self {
        Self {
            object_id: object.object_id.raw(),
            name: object.name.clone(),
            zone: ZoneKindDto::from(object.zone),
            owner: seat_index(object.owner),
            controller: seat_index(object.controller),
            tapped: object.tapped,
            face_down: object.face_down,
            is_commander: object.is_commander,
            mana_cost: object.mana_cost.clone(),
            type_line: object.type_line.clone(),
            power: object.power,
            toughness: object.toughness,
            counters: object.counters.clone(),
            attached_to: object.attached_to.as_ref().map(AttachmentTargetDto::from),
            attachments: object.attachments.iter().map(|object_id| object_id.raw()).collect(),
            buffs: object.buffs.clone(),
            command_tax: object.command_tax,
        }
    }
}

#[derive(Serialize)]
pub struct StackObjectViewDto {
    pub object_id: u64,
    pub name: String,
    pub ability_text: Option<String>,
    pub controller: usize,
    pub is_ability: bool,
    pub targets: Vec<TargetViewDto>,
}

impl From<&StackObjectView> for StackObjectViewDto {
    fn from(object: &StackObjectView) -> Self {
        Self {
            object_id: object.object_id.raw(),
            name: object.name.clone(),
            ability_text: object.ability_text.clone(),
            controller: seat_index(object.controller),
            is_ability: object.is_ability,
            targets: object.targets.iter().map(TargetViewDto::from).collect(),
        }
    }
}

#[derive(Serialize)]
pub struct CommanderDamageViewDto {
    pub from_seat: usize,
    pub damage: u32,
}

impl From<&CommanderDamageView> for CommanderDamageViewDto {
    fn from(damage: &CommanderDamageView) -> Self {
        Self {
            from_seat: seat_index(damage.from_seat),
            damage: damage.damage,
        }
    }
}

#[derive(Serialize)]
pub struct PublicPlayerStateDto {
    pub seat: usize,
    pub player_name: String,
    pub eliminated: bool,
    pub life: i32,
    pub hand_size: usize,
    pub library_size: usize,
    pub graveyard: Vec<GameObjectViewDto>,
    pub exile: Vec<GameObjectViewDto>,
    pub command_zone: Vec<GameObjectViewDto>,
    pub poison_counters: u32,
    pub commander_damage: Vec<CommanderDamageViewDto>,
}

impl From<&PublicPlayerState> for PublicPlayerStateDto {
    fn from(player: &PublicPlayerState) -> Self {
        Self {
            seat: seat_index(player.seat),
            player_name: player.player_name.clone(),
            eliminated: player.eliminated,
            life: player.life,
            hand_size: player.hand_size,
            library_size: player.library_size,
            graveyard: player.graveyard.iter().map(GameObjectViewDto::from).collect(),
            exile: player.exile.iter().map(GameObjectViewDto::from).collect(),
            command_zone: player.command_zone.iter().map(GameObjectViewDto::from).collect(),
            poison_counters: player.poison_counters,
            commander_damage: player.commander_damage.iter().map(CommanderDamageViewDto::from).collect(),
        }
    }
}

#[derive(Serialize)]
pub struct AttackerViewDto {
    pub creature: u64,
    pub target: AttackTargetViewDto,
}

impl From<&AttackerView> for AttackerViewDto {
    fn from(attacker: &AttackerView) -> Self {
        Self {
            creature: attacker.creature.raw(),
            target: AttackTargetViewDto::from(&attacker.target),
        }
    }
}

#[derive(Serialize)]
pub struct BlockerViewDto {
    pub blocker: u64,
    pub attacker: u64,
}

impl From<&BlockerView> for BlockerViewDto {
    fn from(blocker: &BlockerView) -> Self {
        Self {
            blocker: blocker.blocker.raw(),
            attacker: blocker.attacker.raw(),
        }
    }
}

#[derive(Serialize)]
pub struct CombatViewDto {
    pub attacking_seat: Option<usize>,
    pub attackers: Vec<AttackerViewDto>,
    pub blockers: Vec<BlockerViewDto>,
}

impl From<&CombatView> for CombatViewDto {
    fn from(combat: &CombatView) -> Self {
        Self {
            attacking_seat: combat.attacking_seat.map(seat_index),
            attackers: combat.attackers.iter().map(AttackerViewDto::from).collect(),
            blockers: combat.blockers.iter().map(BlockerViewDto::from).collect(),
        }
    }
}

#[derive(Serialize)]
pub struct PublicGameStateDto {
    pub game_id: String,
    pub status: GameStatusDto,
    pub round: u32,
    pub turn: u32,
    pub phase: String,
    pub step: Option<String>,
    pub active_seat: Option<usize>,
    pub priority_seat: Option<usize>,
    pub players: Vec<PublicPlayerStateDto>,
    pub battlefield: Vec<GameObjectViewDto>,
    pub stack: Vec<StackObjectViewDto>,
    pub combat: Option<CombatViewDto>,
}

impl From<&PublicGameState> for PublicGameStateDto {
    fn from(state: &PublicGameState) -> Self {
        Self {
            game_id: state.game_id.to_string(),
            status: GameStatusDto::from(state.status),
            round: state.round,
            turn: state.turn,
            phase: state.phase.clone(),
            step: state.step.clone(),
            active_seat: state.active_seat.map(seat_index),
            priority_seat: state.priority_seat.map(seat_index),
            players: state.players.iter().map(PublicPlayerStateDto::from).collect(),
            battlefield: state.battlefield.iter().map(GameObjectViewDto::from).collect(),
            stack: state.stack.iter().map(StackObjectViewDto::from).collect(),
            combat: state.combat.as_ref().map(CombatViewDto::from),
        }
    }
}

#[derive(Serialize)]
pub struct PriorityActionViewDto {
    pub index: usize,
    pub kind: String,
    pub label: String,
}

impl From<&PriorityActionView> for PriorityActionViewDto {
    fn from(action: &PriorityActionView) -> Self {
        Self {
            index: action.index,
            kind: action.kind.clone(),
            label: action.label.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct SelectableObjectViewDto {
    pub object_id: u64,
    pub name: String,
    pub legal: bool,
}

impl From<&SelectableObjectView> for SelectableObjectViewDto {
    fn from(object: &SelectableObjectView) -> Self {
        Self {
            object_id: object.object_id.raw(),
            name: object.name.clone(),
            legal: object.legal,
        }
    }
}

#[derive(Serialize)]
pub struct ObjectOptionViewDto {
    pub object_id: u64,
    pub name: String,
}

impl From<&ObjectOptionView> for ObjectOptionViewDto {
    fn from(object: &ObjectOptionView) -> Self {
        Self {
            object_id: object.object_id.raw(),
            name: object.name.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct OptionViewDto {
    pub index: usize,
    pub description: String,
    pub legal: bool,
    pub point_cost: u32,
    pub repeatable: bool,
    pub max_count: Option<u32>,
}

impl From<&OptionView> for OptionViewDto {
    fn from(option: &OptionView) -> Self {
        Self {
            index: option.index,
            description: option.description.clone(),
            legal: option.legal,
            point_cost: option.point_cost,
            repeatable: option.repeatable,
            max_count: option.max_count,
        }
    }
}

#[derive(Serialize)]
pub struct AttackerOptionViewDto {
    pub creature: ObjectOptionViewDto,
    pub valid_targets: Vec<AttackTargetViewDto>,
    pub must_attack: bool,
}

impl From<&AttackerOptionView> for AttackerOptionViewDto {
    fn from(option: &AttackerOptionView) -> Self {
        Self {
            creature: ObjectOptionViewDto::from(&option.creature),
            valid_targets: option.valid_targets.iter().map(AttackTargetViewDto::from).collect(),
            must_attack: option.must_attack,
        }
    }
}

#[derive(Serialize)]
pub struct BlockerOptionViewDto {
    pub attacker: ObjectOptionViewDto,
    pub valid_blockers: Vec<ObjectOptionViewDto>,
    pub min_blockers: usize,
}

impl From<&BlockerOptionView> for BlockerOptionViewDto {
    fn from(option: &BlockerOptionView) -> Self {
        Self {
            attacker: ObjectOptionViewDto::from(&option.attacker),
            valid_blockers: option.valid_blockers.iter().map(ObjectOptionViewDto::from).collect(),
            min_blockers: option.min_blockers,
        }
    }
}

#[derive(Serialize)]
pub struct DistributeTargetViewDto {
    pub target: TargetViewDto,
    pub name: String,
}

impl From<&DistributeTargetView> for DistributeTargetViewDto {
    fn from(target: &DistributeTargetView) -> Self {
        Self {
            target: TargetViewDto::from(&target.target),
            name: target.name.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct CounterOptionViewDto {
    pub index: usize,
    pub name: String,
    pub description: String,
    pub available: u32,
}

impl From<&CounterOptionView> for CounterOptionViewDto {
    fn from(option: &CounterOptionView) -> Self {
        Self {
            index: option.index,
            name: option.name.clone(),
            description: option.description.clone(),
            available: option.available,
        }
    }
}

#[derive(Serialize)]
pub struct PlayerOptionViewDto {
    pub seat: usize,
    pub name: String,
}

impl From<&PlayerOptionView> for PlayerOptionViewDto {
    fn from(option: &PlayerOptionView) -> Self {
        Self {
            seat: seat_index(option.seat),
            name: option.name.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct TargetRequirementViewDto {
    pub description: String,
    pub min_targets: usize,
    pub max_targets: Option<usize>,
    pub legal_targets: Vec<TargetViewDto>,
    pub legal_target_sets: Vec<Vec<TargetViewDto>>,
    pub additional_target_budget: usize,
}

impl From<&TargetRequirementView> for TargetRequirementViewDto {
    fn from(requirement: &TargetRequirementView) -> Self {
        Self {
            description: requirement.description.clone(),
            min_targets: requirement.min_targets,
            max_targets: requirement.max_targets,
            legal_targets: requirement.legal_targets.iter().map(TargetViewDto::from).collect(),
            legal_target_sets: requirement
                .legal_target_sets
                .iter()
                .map(|set| set.iter().map(TargetViewDto::from).collect())
                .collect(),
            additional_target_budget: requirement.additional_target_budget,
        }
    }
}

#[derive(Serialize)]
pub struct ManaActivationViewDto {
    pub source: u64,
    pub source_name: Option<String>,
    pub ability_index: usize,
}

impl From<&ManaActivationView> for ManaActivationViewDto {
    fn from(activation: &ManaActivationView) -> Self {
        Self {
            source: activation.source.raw(),
            source_name: activation.source_name.clone(),
            ability_index: activation.ability_index,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GameActionChoicesDto {
    Priority {
        actions: Vec<PriorityActionViewDto>,
    },
    Boolean {
        description: String,
        can_accept: bool,
        source: Option<String>,
        source_name: Option<String>,
    },
    Number {
        description: String,
        min: u32,
        max: u32,
        is_x_value: bool,
        source: Option<String>,
    },
    Text {
        description: String,
        placeholder: Option<String>,
        initial_value: Option<String>,
        require_known_value: bool,
        allowed_names: Option<Vec<String>>,
        source: Option<String>,
    },
    Objects {
        description: String,
        source: Option<String>,
        candidates: Vec<SelectableObjectViewDto>,
        min: usize,
        max: Option<usize>,
        allow_partial_completion: bool,
    },
    Options {
        description: String,
        source: Option<String>,
        options: Vec<OptionViewDto>,
        min: usize,
        max: usize,
    },
    Order {
        description: String,
        source: Option<String>,
        items: Vec<ObjectOptionViewDto>,
        private: bool,
    },
    Attackers {
        options: Vec<AttackerOptionViewDto>,
    },
    Blockers {
        options: Vec<BlockerOptionViewDto>,
    },
    Distribution {
        description: String,
        source: Option<String>,
        total: u32,
        min_per_target: u32,
        targets: Vec<DistributeTargetViewDto>,
    },
    Colors {
        description: String,
        source: Option<String>,
        count: u32,
        same_color: bool,
        distinct_colors: bool,
        available_colors: Vec<String>,
    },
    Counters {
        target: TargetViewDto,
        target_name: String,
        min_total: u64,
        max_total: u64,
        available: Vec<CounterOptionViewDto>,
        source: Option<String>,
    },
    Partition {
        description: String,
        source: Option<String>,
        cards: Vec<ObjectOptionViewDto>,
        primary_label: String,
        secondary_label: String,
    },
    Proliferate {
        permanents: Vec<ObjectOptionViewDto>,
        players: Vec<PlayerOptionViewDto>,
    },
    Targets {
        context: String,
        source: Option<String>,
        requirements: Vec<TargetRequirementViewDto>,
    },
    ManaPayment {
        subject: String,
        source: Option<String>,
        payable: bool,
        plan_id: u64,
        request_hash: u64,
        life_to_pay: u32,
        mana_ability_steps: Vec<ManaActivationViewDto>,
        warnings: Vec<String>,
    },
}

impl From<&GameActionChoices> for GameActionChoicesDto {
    fn from(choices: &GameActionChoices) -> Self {
        match choices {
            GameActionChoices::Priority { actions } => GameActionChoicesDto::Priority {
                actions: actions.iter().map(PriorityActionViewDto::from).collect(),
            },
            GameActionChoices::Boolean {
                description,
                can_accept,
                source,
                source_name,
            } => GameActionChoicesDto::Boolean {
                description: description.clone(),
                can_accept: *can_accept,
                source: source.clone(),
                source_name: source_name.clone(),
            },
            GameActionChoices::Number {
                description,
                min,
                max,
                is_x_value,
                source,
            } => GameActionChoicesDto::Number {
                description: description.clone(),
                min: *min,
                max: *max,
                is_x_value: *is_x_value,
                source: source.clone(),
            },
            GameActionChoices::Text {
                description,
                placeholder,
                initial_value,
                rule,
                source,
            } => {
                let (require_known_value, allowed_names) = match rule {
                    TextRule::Any => (false, None),
                    TextRule::KnownNames(names) => (true, Some(names.clone())),
                };
                GameActionChoicesDto::Text {
                    description: description.clone(),
                    placeholder: placeholder.clone(),
                    initial_value: initial_value.clone(),
                    require_known_value,
                    allowed_names,
                    source: source.clone(),
                }
            }
            GameActionChoices::Objects {
                description,
                source,
                candidates,
                min,
                max,
                allow_partial_completion,
            } => GameActionChoicesDto::Objects {
                description: description.clone(),
                source: source.clone(),
                candidates: candidates.iter().map(SelectableObjectViewDto::from).collect(),
                min: *min,
                max: *max,
                allow_partial_completion: *allow_partial_completion,
            },
            GameActionChoices::Options {
                description,
                source,
                options,
                min,
                max,
            } => GameActionChoicesDto::Options {
                description: description.clone(),
                source: source.clone(),
                options: options.iter().map(OptionViewDto::from).collect(),
                min: *min,
                max: *max,
            },
            GameActionChoices::Order {
                description,
                source,
                items,
                private,
            } => GameActionChoicesDto::Order {
                description: description.clone(),
                source: source.clone(),
                items: items.iter().map(ObjectOptionViewDto::from).collect(),
                private: *private,
            },
            GameActionChoices::Attackers { options } => GameActionChoicesDto::Attackers {
                options: options.iter().map(AttackerOptionViewDto::from).collect(),
            },
            GameActionChoices::Blockers { options } => GameActionChoicesDto::Blockers {
                options: options.iter().map(BlockerOptionViewDto::from).collect(),
            },
            GameActionChoices::Distribution {
                description,
                source,
                total,
                min_per_target,
                targets,
            } => GameActionChoicesDto::Distribution {
                description: description.clone(),
                source: source.clone(),
                total: *total,
                min_per_target: *min_per_target,
                targets: targets.iter().map(DistributeTargetViewDto::from).collect(),
            },
            GameActionChoices::Colors {
                description,
                source,
                count,
                constraint,
                available_colors,
            } => {
                let (same_color, distinct_colors) = match constraint {
                    ColorConstraint::Any => (false, false),
                    ColorConstraint::SameColor => (true, false),
                    ColorConstraint::DistinctColors => (false, true),
                };
                GameActionChoicesDto::Colors {
                    description: description.clone(),
                    source: source.clone(),
                    count: *count,
                    same_color,
                    distinct_colors,
                    available_colors: available_colors.clone(),
                }
            }
            GameActionChoices::Counters {
                target,
                target_name,
                min_total,
                max_total,
                available,
                source,
            } => GameActionChoicesDto::Counters {
                target: TargetViewDto::from(target),
                target_name: target_name.clone(),
                min_total: *min_total,
                max_total: *max_total,
                available: available.iter().map(CounterOptionViewDto::from).collect(),
                source: source.clone(),
            },
            GameActionChoices::Partition {
                description,
                source,
                cards,
                primary_label,
                secondary_label,
            } => GameActionChoicesDto::Partition {
                description: description.clone(),
                source: source.clone(),
                cards: cards.iter().map(ObjectOptionViewDto::from).collect(),
                primary_label: primary_label.clone(),
                secondary_label: secondary_label.clone(),
            },
            GameActionChoices::Proliferate { permanents, players } => GameActionChoicesDto::Proliferate {
                permanents: permanents.iter().map(ObjectOptionViewDto::from).collect(),
                players: players.iter().map(PlayerOptionViewDto::from).collect(),
            },
            GameActionChoices::Targets {
                context,
                source,
                requirements,
            } => GameActionChoicesDto::Targets {
                context: context.clone(),
                source: source.clone(),
                requirements: requirements.iter().map(TargetRequirementViewDto::from).collect(),
            },
            GameActionChoices::ManaPayment {
                subject,
                source,
                payable,
                plan_id,
                request_hash,
                life_to_pay,
                mana_ability_steps,
                warnings,
            } => GameActionChoicesDto::ManaPayment {
                subject: subject.clone(),
                source: source.clone(),
                payable: *payable,
                plan_id: *plan_id,
                request_hash: *request_hash,
                life_to_pay: *life_to_pay,
                mana_ability_steps: mana_ability_steps.iter().map(ManaActivationViewDto::from).collect(),
                warnings: warnings.clone(),
            },
        }
    }
}

#[derive(Serialize)]
pub struct PendingGameActionDto {
    pub action_id: String,
    pub seat: usize,
    pub prompt: Option<String>,
    pub significant: bool,
    pub expires_at: Option<DateTime<Utc>>,
    pub submission_template: serde_json::Value,
    pub next_step: String,
    pub choices: GameActionChoicesDto,
}

impl From<&PendingGameAction> for PendingGameActionDto {
    fn from(action: &PendingGameAction) -> Self {
        let (significant, next_step) = pending_action_hints(action);
        Self {
            action_id: action.action_id.to_string(),
            seat: seat_index(action.seat),
            prompt: action.choices.prompt().map(str::to_owned),
            significant,
            expires_at: action.expires_at,
            submission_template: submission_template(&action.choices),
            next_step,
            choices: GameActionChoicesDto::from(&action.choices),
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GameActionsViewDto {
    Pending {
        action: PendingGameActionDto,
    },
    MessagePending {
        round: MessageRoundViewDto,
        recent_messages: Vec<GameMessageDto>,
        next_step: String,
        submission_template: serde_json::Value,
    },
    Waiting,
    Eliminated,
    Terminal {
        outcome: Option<GameOutcomeDto>,
        error: Option<String>,
    },
}

impl GameActionsViewDto {
    pub fn from_view_with_messages(view: &GameActionsView, recent_messages: &[GameMessage]) -> Self {
        match view {
            GameActionsView::Pending(action) => GameActionsViewDto::Pending {
                action: PendingGameActionDto::from(action),
            },
            GameActionsView::MessagePending(round) => GameActionsViewDto::MessagePending {
                round: MessageRoundViewDto::from(round),
                recent_messages: recent_messages.iter().map(GameMessageDto::from).collect(),
                next_step: message_priority_next_step(round, recent_messages),
                submission_template: message_priority_template(),
            },
            GameActionsView::Waiting => GameActionsViewDto::Waiting,
            GameActionsView::Eliminated => GameActionsViewDto::Eliminated,
            GameActionsView::Terminal(terminal) => GameActionsViewDto::Terminal {
                outcome: terminal.outcome().map(GameOutcomeDto::from),
                error: terminal.error().map(str::to_owned),
            },
        }
    }
}

impl From<&GameActionsView> for GameActionsViewDto {
    fn from(view: &GameActionsView) -> Self { Self::from_view_with_messages(view, &[]) }
}

#[derive(Serialize)]
pub struct SeatGameStateDto {
    pub seat: usize,
    pub public: PublicGameStateDto,
    pub hand: Vec<GameObjectViewDto>,
    pub pending_game_action: Option<PendingGameActionDto>,
}

impl From<&SeatGameState> for SeatGameStateDto {
    fn from(state: &SeatGameState) -> Self {
        Self {
            seat: seat_index(state.seat),
            public: PublicGameStateDto::from(&state.public),
            hand: state.hand.iter().map(GameObjectViewDto::from).collect(),
            pending_game_action: state.pending_game_action.as_ref().map(PendingGameActionDto::from),
        }
    }
}

#[derive(Serialize)]
pub struct FullPlayerHiddenStateDto {
    pub seat: usize,
    pub hand: Vec<GameObjectViewDto>,
    pub library: Vec<GameObjectViewDto>,
}

impl From<&FullPlayerHiddenState> for FullPlayerHiddenStateDto {
    fn from(state: &FullPlayerHiddenState) -> Self {
        Self {
            seat: seat_index(state.seat),
            hand: state.hand.iter().map(GameObjectViewDto::from).collect(),
            library: state.library.iter().map(GameObjectViewDto::from).collect(),
        }
    }
}

#[derive(Serialize)]
pub struct FullGameStateDto {
    pub public: PublicGameStateDto,
    pub hidden: Vec<FullPlayerHiddenStateDto>,
    pub pending_game_action: Option<PendingGameActionDto>,
    pub seed: Option<u64>,
}

impl From<&FullGameState> for FullGameStateDto {
    fn from(state: &FullGameState) -> Self {
        Self {
            public: PublicGameStateDto::from(&state.public),
            hidden: state.hidden.iter().map(FullPlayerHiddenStateDto::from).collect(),
            pending_game_action: state.pending_game_action.as_ref().map(PendingGameActionDto::from),
            seed: state.seed,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "view", rename_all = "snake_case")]
pub enum GameStateViewDto {
    Public { state: PublicGameStateDto },
    Seat { state: SeatGameStateDto },
    Full { state: FullGameStateDto },
}

impl From<&GameStateView> for GameStateViewDto {
    fn from(view: &GameStateView) -> Self {
        match view {
            GameStateView::Public(state) => GameStateViewDto::Public {
                state: PublicGameStateDto::from(state),
            },
            GameStateView::Seat(state) => GameStateViewDto::Seat {
                state: SeatGameStateDto::from(state),
            },
            GameStateView::Full(state) => GameStateViewDto::Full {
                state: FullGameStateDto::from(state),
            },
        }
    }
}

#[derive(Serialize)]
pub struct SubmissionOutcomeDto {
    pub action_id: String,
    pub seat: usize,
}

impl From<&SubmissionOutcome> for SubmissionOutcomeDto {
    fn from(outcome: &SubmissionOutcome) -> Self {
        Self {
            action_id: outcome.action_id.to_string(),
            seat: seat_index(outcome.seat),
        }
    }
}

#[derive(Serialize)]
pub struct SubmitGameActionResponse {
    pub outcome: SubmissionOutcomeDto,
    pub view: GameStateViewDto,
    /// Present only when the committed action succeeded but its thought could
    /// not be journaled; callers should see the partial success.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thought_error: Option<String>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventVisibilityDto {
    Public,
    Seat { seat: usize },
    FullOnly,
}

impl From<&EventVisibility> for EventVisibilityDto {
    fn from(visibility: &EventVisibility) -> Self {
        match visibility {
            EventVisibility::Public => EventVisibilityDto::Public,
            EventVisibility::Seat(seat) => EventVisibilityDto::Seat { seat: seat_index(*seat) },
            EventVisibility::FullOnly => EventVisibilityDto::FullOnly,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HistoryPayloadDto {
    Game {
        round: u32,
        turn: u32,
        phase: Option<String>,
        kind: String,
        category: HistoryEventCategory,
        actor: Option<usize>,
        object: Option<String>,
        source: Option<String>,
        summary: String,
        amount: Option<u32>,
        life: Option<i32>,
    },
    ThoughtRecorded {
        thought_id: u64,
        seat: usize,
        text: String,
        created_at: DateTime<Utc>,
    },
}

impl From<&HistoryPayload> for HistoryPayloadDto {
    fn from(payload: &HistoryPayload) -> Self {
        match payload {
            HistoryPayload::Game(event) => HistoryPayloadDto::Game {
                round: event.round,
                turn: event.turn,
                phase: event.phase.clone(),
                kind: event.kind.clone(),
                category: event.category,
                actor: event.actor.map(seat_index),
                object: event.object.clone(),
                source: event.source.clone(),
                summary: event.summary.clone(),
                amount: event.amount,
                life: event.life,
            },
            HistoryPayload::ThoughtRecorded(thought) => HistoryPayloadDto::ThoughtRecorded {
                thought_id: thought.thought_id.raw(),
                seat: seat_index(thought.seat),
                text: thought.text.clone(),
                created_at: thought.created_at,
            },
        }
    }
}

#[derive(Serialize)]
pub struct HistoryEventDto {
    pub seq: u64,
    pub occurred_at: DateTime<Utc>,
    pub visibility: EventVisibilityDto,
    pub payload: HistoryPayloadDto,
}

impl From<&HistoryEvent> for HistoryEventDto {
    fn from(event: &HistoryEvent) -> Self {
        Self {
            seq: event.seq.raw(),
            occurred_at: event.occurred_at,
            visibility: EventVisibilityDto::from(&event.visibility),
            payload: HistoryPayloadDto::from(&event.payload),
        }
    }
}

#[derive(Serialize)]
pub struct HistoryPageDto {
    pub events: Vec<HistoryEventDto>,
    pub total: usize,
    pub next_offset: Option<usize>,
}

impl From<&HistoryPage> for HistoryPageDto {
    fn from(page: &HistoryPage) -> Self {
        Self {
            events: page.events.iter().map(HistoryEventDto::from).collect(),
            total: page.total,
            next_offset: page.next_offset,
        }
    }
}

#[derive(Serialize)]
pub struct ThoughtDto {
    pub thought_id: u64,
    pub game_id: String,
    pub seat: usize,
    pub text: String,
    pub created_at: DateTime<Utc>,
}

impl From<&Thought> for ThoughtDto {
    fn from(thought: &Thought) -> Self {
        Self {
            thought_id: thought.thought_id.raw(),
            game_id: thought.game_id.to_string(),
            seat: seat_index(thought.seat),
            text: thought.text.clone(),
            created_at: thought.created_at,
        }
    }
}

#[derive(Serialize)]
pub struct ThoughtPageDto {
    pub thoughts: Vec<ThoughtDto>,
    pub next: Option<u64>,
}

impl From<&ThoughtPage> for ThoughtPageDto {
    fn from(page: &ThoughtPage) -> Self {
        Self {
            thoughts: page.thoughts.iter().map(ThoughtDto::from).collect(),
            next: page.next.map(ThoughtId::raw),
        }
    }
}

#[derive(Serialize)]
pub struct GameMessageDto {
    pub message_id: u64,
    pub game_id: String,
    pub seat: usize,
    pub player_name: String,
    pub text: String,
    pub round: u32,
    pub turn: u32,
    pub phase: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl From<&GameMessage> for GameMessageDto {
    fn from(message: &GameMessage) -> Self {
        Self {
            message_id: message.message_id.raw(),
            game_id: message.game_id.to_string(),
            seat: seat_index(message.seat),
            player_name: message.player_name.clone(),
            text: message.text.clone(),
            round: message.round,
            turn: message.turn,
            phase: message.phase.clone(),
            created_at: message.created_at,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageRoundTriggerDto {
    Manual,
    TurnStart,
    RoundBoundary,
    SignificantEvent,
}

impl From<MessageRoundTrigger> for MessageRoundTriggerDto {
    fn from(trigger: MessageRoundTrigger) -> Self {
        match trigger {
            MessageRoundTrigger::Manual => MessageRoundTriggerDto::Manual,
            MessageRoundTrigger::TurnStart => MessageRoundTriggerDto::TurnStart,
            MessageRoundTrigger::RoundBoundary => MessageRoundTriggerDto::RoundBoundary,
            MessageRoundTrigger::SignificantEvent => MessageRoundTriggerDto::SignificantEvent,
        }
    }
}

#[derive(Serialize)]
pub struct MessageRoundViewDto {
    pub round_id: String,
    pub current_responder: usize,
    pub last_message_id: u64,
    pub expires_at: DateTime<Utc>,
    pub trigger: MessageRoundTriggerDto,
}

impl From<&MessageRoundView> for MessageRoundViewDto {
    fn from(round: &MessageRoundView) -> Self {
        Self {
            round_id: round.round_id.to_string(),
            current_responder: seat_index(round.current_responder),
            last_message_id: round.last_message_id.raw(),
            expires_at: round.expires_at,
            trigger: MessageRoundTriggerDto::from(round.trigger),
        }
    }
}

#[derive(Serialize)]
pub struct MessagePageDto {
    pub messages: Vec<GameMessageDto>,
    pub next: Option<u64>,
    pub round: Option<MessageRoundViewDto>,
    /// Whether the web adapter has a server TTS provider configured; the web
    /// layer sets this, other adapters leave it false.
    pub tts_enabled: bool,
}

impl From<&MessagePage> for MessagePageDto {
    fn from(page: &MessagePage) -> Self {
        Self {
            messages: page.messages.iter().map(GameMessageDto::from).collect(),
            next: page.next.map(MessageId::raw),
            round: page.round.as_ref().map(MessageRoundViewDto::from),
            tts_enabled: false,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PassMessagePriorityResponse {
    Open { round: MessageRoundViewDto },
    Closed,
}

impl From<Option<MessageRoundView>> for PassMessagePriorityResponse {
    fn from(round: Option<MessageRoundView>) -> Self {
        match round {
            Some(round) => PassMessagePriorityResponse::Open {
                round: MessageRoundViewDto::from(&round),
            },
            None => PassMessagePriorityResponse::Closed,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdateEventDto {
    MessagePosted {
        message: GameMessageDto,
    },
    MessagePriority {
        round: MessageRoundViewDto,
        recent_messages: Vec<GameMessageDto>,
        next_step: String,
        submission_template: serde_json::Value,
    },
    MessagePriorityExpired {
        round_id: String,
        seat: usize,
        message_id: u64,
        expires_at: DateTime<Utc>,
    },
    MessageRoundClosed {
        round_id: String,
    },
    GameActionPending {
        action: PendingGameActionDto,
    },
    GameFinished {
        outcome: Option<GameOutcomeDto>,
        error: Option<String>,
    },
}

impl UpdateEventDto {
    pub fn from_with_messages(event: &UpdateEvent, recent_messages: &[GameMessage]) -> Self {
        match event {
            UpdateEvent::MessagePosted(message) => UpdateEventDto::MessagePosted {
                message: GameMessageDto::from(message.as_ref()),
            },
            UpdateEvent::MessagePriority(round) => UpdateEventDto::MessagePriority {
                round: MessageRoundViewDto::from(round.as_ref()),
                recent_messages: recent_messages.iter().map(GameMessageDto::from).collect(),
                next_step: message_priority_next_step(round.as_ref(), recent_messages),
                submission_template: message_priority_template(),
            },
            UpdateEvent::MessagePriorityExpired {
                round_id,
                seat,
                message_id,
                expires_at,
            } => UpdateEventDto::MessagePriorityExpired {
                round_id: round_id.to_string(),
                seat: seat_index(*seat),
                message_id: message_id.raw(),
                expires_at: *expires_at,
            },
            UpdateEvent::MessageRoundClosed { round_id } => UpdateEventDto::MessageRoundClosed {
                round_id: round_id.to_string(),
            },
            UpdateEvent::GameActionPending(action) => UpdateEventDto::GameActionPending {
                action: PendingGameActionDto::from(action.as_ref()),
            },
            UpdateEvent::GameFinished(terminal) => UpdateEventDto::GameFinished {
                outcome: terminal.outcome().map(GameOutcomeDto::from),
                error: terminal.error().map(str::to_owned),
            },
        }
    }
}

impl From<&UpdateEvent> for UpdateEventDto {
    fn from(event: &UpdateEvent) -> Self { Self::from_with_messages(event, &[]) }
}

pub struct UpdateBatchDto {
    pub cursor: u64,
    pub events: Vec<UpdateEventDto>,
    pub metadata: GameMetadataDto,
    pub seat_state: Option<SeatGameStateDto>,
}

impl Serialize for UpdateBatchDto {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(None)?;
        // Decimal string: a resumed-game cursor can exceed 2^53 - 1, which JSON
        // clients that parse numbers as IEEE-754 doubles (JS, LLM tool calls)
        // would round and then replay stale batches with.
        map.serialize_entry("cursor", &self.cursor.to_string())?;
        map.serialize_entry("events", &self.events)?;
        map.serialize_entry("metadata", &self.metadata)?;
        // Top-level status/outcome/error stay for wire compatibility but are
        // derived from metadata so they cannot disagree.
        map.serialize_entry("status", &self.metadata.status)?;
        map.serialize_entry("outcome", &self.metadata.outcome)?;
        map.serialize_entry("error", &self.metadata.error)?;
        map.serialize_entry("seat_state", &self.seat_state)?;
        map.end()
    }
}

impl UpdateBatchDto {
    pub fn from_batch(batch: &UpdateBatch, seat_state: Option<&SeatGameState>) -> Self {
        Self::from_batch_with_messages(batch, seat_state, &[])
    }

    pub fn from_batch_with_messages(
        batch: &UpdateBatch,
        seat_state: Option<&SeatGameState>,
        recent_messages: &[GameMessage],
    ) -> Self {
        Self {
            cursor: batch.cursor.raw(),
            events: batch
                .events
                .iter()
                .map(|event| UpdateEventDto::from_with_messages(event, recent_messages))
                .collect(),
            metadata: GameMetadataDto::from(&batch.metadata),
            seat_state: seat_state.map(SeatGameStateDto::from),
        }
    }
}

impl From<&UpdateBatch> for UpdateBatchDto {
    fn from(batch: &UpdateBatch) -> Self { Self::from_batch(batch, None) }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use agent_knights_core::{
        GameId, GameMetadata, GameTimeline, InMemoryGameTimeline, PriorityPromptPolicy, SeatId, SeatMetadata, SimulatorRevision,
        TokenSigner,
    };
    use agent_knights_game::{Game, GameConfig, GameHandle, GameRuntimeSettings};

    use super::*;

    fn game_metadata(game_id: GameId, now: DateTime<Utc>) -> GameMetadata {
        GameMetadata {
            game_id,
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
                deck_name: "Deck".to_owned(),
                commanders: Vec::new(),
            }],
            created_at: now,
            updated_at: now,
        }
    }

    fn ready_status() -> CreateStatus {
        let game_id = GameId::new();
        let signer = TokenSigner::ephemeral();
        let now = Utc::now();
        let metadata = game_metadata(game_id, now);
        let timeline: Arc<dyn GameTimeline> = Arc::new(InMemoryGameTimeline::new());
        let game = Arc::new(Game::new(GameConfig {
            id: game_id,
            token_signer: signer.clone(),
            timeline,
            game_store: None,
            message_store: None,
            metadata: metadata.clone(),
            seed: 1,
            settings: GameRuntimeSettings {
                message_timeout: chrono::Duration::seconds(60),
                action_timeout: chrono::Duration::seconds(120),
                ..GameRuntimeSettings::default()
            },
            silent_seats: Default::default(),
            simulator_revision: SimulatorRevision::CURRENT,
            priority_prompt_policy: PriorityPromptPolicy::CURRENT,
            replay_progress: None,
        }));
        let seat = SeatId::from_index(0);
        let created = CreatedGame {
            game: GameHandle::new(game),
            metadata,
            seat_tokens: vec![signer.issue_seat(game_id, seat).unwrap()],
            seat_handles: vec![signer.issue_seat_handle(game_id, seat).unwrap()],
            spectator_token: signer.issue_spectator(game_id).unwrap(),
            admin_token: signer.issue_admin(game_id).unwrap(),
        };
        CreateStatus::ready(game_id, created)
    }

    #[test]
    fn create_status_browser_projection_omits_core_tokens() {
        let status = ready_status();
        let value = serde_json::to_value(CreateStatusResponse::browser(&status)).unwrap();
        assert_eq!(value["state"], "ready");
        assert!(value.get("spectator_token").is_none(), "{value}");
        assert!(value.get("admin_token").is_none(), "{value}");
        assert_eq!(value["seat_tokens"].as_array().unwrap().len(), 1);
        assert_eq!(value["seat_handles"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn create_status_mcp_projection_includes_core_tokens_only_when_ready() {
        let status = ready_status();
        let ready = serde_json::to_value(CreateStatusResponse::with_core_tokens(&status)).unwrap();
        assert!(ready["spectator_token"].is_string(), "{ready}");
        assert!(ready["admin_token"].is_string(), "{ready}");

        let pending = CreateStatus {
            game_id: GameId::new(),
            state: CreateState::Creating,
            phase: CreatePhase::ResolvingDecks,
            progress_percent: 0,
            message: None,
            updated_at: Utc::now(),
            created: None,
        };
        let creating = serde_json::to_value(CreateStatusResponse::with_core_tokens(&pending)).unwrap();
        assert!(creating.get("spectator_token").is_none(), "{creating}");
        assert!(creating.get("admin_token").is_none(), "{creating}");
        assert!(creating["metadata"].is_null(), "{creating}");
    }

    #[test]
    fn update_batch_cursor_serializes_as_a_decimal_string() {
        let now = Utc::now();
        let metadata = game_metadata(GameId::new(), now);
        // Above 2^53 - 1: a JSON number here loses precision in JS/LLM clients.
        let cursor = (1u64 << 53) + 7;
        let dto = UpdateBatchDto {
            cursor,
            events: Vec::new(),
            metadata: GameMetadataDto::from(&metadata),
            seat_state: None,
        };
        let value = serde_json::to_value(&dto).unwrap();
        assert_eq!(value["cursor"], serde_json::Value::String(cursor.to_string()));
    }
}
