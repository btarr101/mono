use std::str::FromStr;

use agent_knights_core::{
    AttackTargetInput, AttackerInput, BlockerInput, CoreError, CounterAllocationInput, DistributionInput, GameActionPayload,
    GameHistoryEvent, GameId, GameMetadata, GameObjectId, GameOutcome, GameSetup, GameStatus, GameTerminal, HistoryEventCategory,
    HistoryPayload, ManaPaymentAction, ManaPaymentInput, NarrationSettings, PassUntil, PriorityPromptPolicy, ProliferateInput,
    SeatAgentKind, SeatAgentSettings, SeatId, SeatMetadata, SeatSetup, SimulatorRevision, SimulatorRevisionSegment,
    TableTalkMode, TargetInput, ThoughtId, ThoughtRecorded,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::error::storage_error;

fn dto_error(error: impl std::fmt::Display) -> CoreError { storage_error("persistence record conversion failed", error) }

#[derive(Clone, Debug, Serialize, Deserialize)]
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

impl From<GameStatusDto> for GameStatus {
    fn from(status: GameStatusDto) -> Self {
        match status {
            GameStatusDto::Running => GameStatus::Running,
            GameStatusDto::Finished => GameStatus::Finished,
            GameStatusDto::Aborted => GameStatus::Aborted,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum GameOutcomeDto {
    Winner { seat: usize, reason: String },
    Draw { reason: String },
}

impl From<&GameOutcome> for GameOutcomeDto {
    fn from(outcome: &GameOutcome) -> Self {
        match outcome {
            GameOutcome::Winner { seat, reason } => GameOutcomeDto::Winner {
                seat: seat.index(),
                reason: reason.clone(),
            },
            GameOutcome::Draw { reason } => GameOutcomeDto::Draw { reason: reason.clone() },
        }
    }
}

impl From<GameOutcomeDto> for GameOutcome {
    fn from(outcome: GameOutcomeDto) -> Self {
        match outcome {
            GameOutcomeDto::Winner { seat, reason } => GameOutcome::Winner {
                seat: SeatId::from_index(seat),
                reason,
            },
            GameOutcomeDto::Draw { reason } => GameOutcome::Draw { reason },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SeatMetadataDto {
    pub seat: usize,
    pub player_name: String,
    pub deck_name: String,
    pub commanders: Vec<String>,
}

impl From<&SeatMetadata> for SeatMetadataDto {
    fn from(seat: &SeatMetadata) -> Self {
        Self {
            seat: seat.seat.index(),
            player_name: seat.player_name.clone(),
            deck_name: seat.deck_name.clone(),
            commanders: seat.commanders.clone(),
        }
    }
}

impl From<SeatMetadataDto> for SeatMetadata {
    fn from(seat: SeatMetadataDto) -> Self {
        Self {
            seat: SeatId::from_index(seat.seat),
            player_name: seat.player_name,
            deck_name: seat.deck_name,
            commanders: seat.commanders,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameMetadataDto {
    pub game_id: String,
    pub status: GameStatusDto,
    #[serde(default)]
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
            active_seat: metadata.active_seat.map(SeatId::index),
            priority_seat: metadata.priority_seat.map(SeatId::index),
            pending_seat: metadata.pending_seat.map(SeatId::index),
            seats: metadata.seats.iter().map(SeatMetadataDto::from).collect(),
            outcome,
            error,
            created_at: metadata.created_at,
            updated_at: metadata.updated_at,
        }
    }
}

impl TryFrom<GameMetadataDto> for GameMetadata {
    type Error = CoreError;

    fn try_from(metadata: GameMetadataDto) -> Result<Self, Self::Error> {
        let terminal = match (metadata.status, metadata.outcome, metadata.error) {
            (GameStatusDto::Running, None, None) => None,
            (GameStatusDto::Finished, Some(outcome), None) => Some(GameTerminal::Finished {
                outcome: GameOutcome::from(outcome),
            }),
            (GameStatusDto::Aborted, None, Some(error)) => Some(GameTerminal::Aborted { error }),
            (status, outcome, error) => {
                return Err(dto_error(format!(
                    "inconsistent game metadata: status={status:?}, outcome={}, error={}",
                    outcome.is_some(),
                    error.is_some()
                )));
            }
        };
        Ok(Self {
            game_id: GameId::from_str(&metadata.game_id).map_err(dto_error)?,
            terminal,
            round: metadata.round,
            turn: metadata.turn,
            phase: metadata.phase,
            step: metadata.step,
            active_seat: metadata.active_seat.map(SeatId::from_index),
            priority_seat: metadata.priority_seat.map(SeatId::from_index),
            pending_seat: metadata.pending_seat.map(SeatId::from_index),
            seats: metadata.seats.into_iter().map(SeatMetadata::from).collect(),
            created_at: metadata.created_at,
            updated_at: metadata.updated_at,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameSetupDto {
    pub decks: Vec<String>,
    pub deck_names: Option<Vec<String>>,
    pub player_names: Option<Vec<String>>,
    pub base_seed: Option<u64>,
    pub max_turns: Option<u32>,
    pub message_timeout_ms: Option<i64>,
    pub action_timeout_ms: Option<i64>,
    #[serde(default)]
    pub greetings: Option<Vec<String>>,
    #[serde(default)]
    pub silent_seats: Option<Vec<usize>>,
    #[serde(default)]
    pub table_talk: Option<TableTalkModeDto>,
    #[serde(default)]
    pub tts: Option<NarrationSettingsDto>,
    #[serde(default)]
    pub priority_prompt_policy: Option<PriorityPromptPolicyDto>,
    #[serde(default)]
    pub simulator_revision: Option<SimulatorRevisionDto>,
    #[serde(default)]
    pub deck_sources: Option<Vec<Option<String>>>,
    #[serde(default)]
    pub simulator_revision_segments: Option<Vec<SimulatorRevisionSegmentDto>>,
    #[serde(default)]
    pub lazy_priority_seats: Option<Vec<usize>>,
    #[serde(default)]
    pub seat_agents: Option<Vec<SeatAgentSettingsDto>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeatAgentKindDto {
    #[default]
    External,
    Integrated,
}

impl From<SeatAgentKind> for SeatAgentKindDto {
    fn from(kind: SeatAgentKind) -> Self {
        match kind {
            SeatAgentKind::External => SeatAgentKindDto::External,
            SeatAgentKind::Integrated => SeatAgentKindDto::Integrated,
        }
    }
}

impl From<SeatAgentKindDto> for SeatAgentKind {
    fn from(kind: SeatAgentKindDto) -> Self {
        match kind {
            SeatAgentKindDto::External => SeatAgentKind::External,
            SeatAgentKindDto::Integrated => SeatAgentKind::Integrated,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatAgentSettingsDto {
    #[serde(default)]
    pub kind: SeatAgentKindDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_prompt: Option<String>,
}

impl From<&SeatAgentSettings> for SeatAgentSettingsDto {
    fn from(settings: &SeatAgentSettings) -> Self {
        Self {
            kind: SeatAgentKindDto::from(settings.kind),
            startup_prompt: settings.startup_prompt.clone(),
        }
    }
}

impl From<SeatAgentSettingsDto> for SeatAgentSettings {
    fn from(settings: SeatAgentSettingsDto) -> Self {
        Self {
            kind: SeatAgentKind::from(settings.kind),
            startup_prompt: settings.startup_prompt,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum NarrationSettingsDto {
    Disabled,
    Enabled {
        #[serde(default)]
        speed: Option<f32>,
        #[serde(default)]
        instructions: Option<String>,
    },
}

impl From<&NarrationSettings> for NarrationSettingsDto {
    fn from(settings: &NarrationSettings) -> Self {
        match settings {
            NarrationSettings::Disabled => NarrationSettingsDto::Disabled,
            NarrationSettings::Enabled { speed, instructions } => NarrationSettingsDto::Enabled {
                speed: *speed,
                instructions: instructions.clone(),
            },
        }
    }
}

impl From<NarrationSettingsDto> for NarrationSettings {
    fn from(dto: NarrationSettingsDto) -> Self {
        match dto {
            NarrationSettingsDto::Disabled => NarrationSettings::Disabled,
            NarrationSettingsDto::Enabled { speed, instructions } => NarrationSettings::Enabled { speed, instructions },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimulatorRevisionSegmentDto {
    pub from_action_index: usize,
    pub simulator_revision: SimulatorRevisionDto,
    #[serde(default)]
    pub priority_prompt_policy: Option<PriorityPromptPolicyDto>,
}

impl From<&SimulatorRevisionSegment> for SimulatorRevisionSegmentDto {
    fn from(segment: &SimulatorRevisionSegment) -> Self {
        Self {
            from_action_index: segment.from_action_index,
            simulator_revision: SimulatorRevisionDto::from(segment.simulator_revision),
            priority_prompt_policy: segment.priority_prompt_policy.map(PriorityPromptPolicyDto::from),
        }
    }
}

impl From<SimulatorRevisionSegmentDto> for SimulatorRevisionSegment {
    fn from(segment: SimulatorRevisionSegmentDto) -> Self {
        Self {
            from_action_index: segment.from_action_index,
            simulator_revision: SimulatorRevision::from(segment.simulator_revision),
            priority_prompt_policy: segment.priority_prompt_policy.map(PriorityPromptPolicy::from),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

impl From<PriorityPromptPolicyDto> for PriorityPromptPolicy {
    fn from(policy: PriorityPromptPolicyDto) -> Self {
        match policy {
            PriorityPromptPolicyDto::Legacy => PriorityPromptPolicy::Legacy,
            PriorityPromptPolicyDto::SkipEmptyStackPasses => PriorityPromptPolicy::SkipEmptyStackPasses,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

impl From<SimulatorRevisionDto> for SimulatorRevision {
    fn from(revision: SimulatorRevisionDto) -> Self {
        match revision {
            SimulatorRevisionDto::LegacyV1 => SimulatorRevision::LegacyV1,
            SimulatorRevisionDto::SkipPolicyV1 => SimulatorRevision::SkipPolicyV1,
            SimulatorRevisionDto::AutoResolveV1 => SimulatorRevision::AutoResolveV1,
            SimulatorRevisionDto::BoundedMenuV1 => SimulatorRevision::BoundedMenuV1,
            SimulatorRevisionDto::QaFixesV1 => SimulatorRevision::QaFixesV1,
            SimulatorRevisionDto::PacingV1 => SimulatorRevision::PacingV1,
            SimulatorRevisionDto::MulliganV1 => SimulatorRevision::MulliganV1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

impl From<TableTalkModeDto> for TableTalkMode {
    fn from(mode: TableTalkModeDto) -> Self {
        match mode {
            TableTalkModeDto::Off => TableTalkMode::Off,
            TableTalkModeDto::TurnStart => TableTalkMode::TurnStart,
            TableTalkModeDto::RoundBoundary => TableTalkMode::RoundBoundary,
            TableTalkModeDto::SignificantEvent => TableTalkMode::SignificantEvent,
        }
    }
}

impl From<&GameSetup> for GameSetupDto {
    fn from(setup: &GameSetup) -> Self {
        let seats = &setup.seats;
        let uniform = |field: fn(&SeatSetup) -> Option<String>| {
            (!seats.iter().all(|seat| field(seat).is_none()))
                .then(|| seats.iter().map(|seat| field(seat).unwrap_or_default()).collect())
        };
        let silent_seats: Vec<usize> = seats
            .iter()
            .enumerate()
            .filter(|(_, seat)| seat.silent)
            .map(|(index, _)| index)
            .collect();
        Self {
            decks: seats.iter().map(|seat| seat.deck.clone()).collect(),
            deck_names: uniform(|seat| seat.deck_name.clone()),
            player_names: uniform(|seat| seat.player_name.clone()),
            base_seed: setup.base_seed,
            max_turns: setup.max_turns,
            message_timeout_ms: setup.message_timeout.map(|duration| duration.num_milliseconds()),
            action_timeout_ms: setup.action_timeout.map(|duration| duration.num_milliseconds()),
            greetings: uniform(|seat| seat.greeting.clone()),
            silent_seats: (!silent_seats.is_empty()).then_some(silent_seats),
            table_talk: setup.table_talk.map(TableTalkModeDto::from),
            tts: setup.tts.as_ref().map(NarrationSettingsDto::from),
            priority_prompt_policy: setup.priority_prompt_policy.map(PriorityPromptPolicyDto::from),
            simulator_revision: setup.simulator_revision.map(SimulatorRevisionDto::from),
            deck_sources: Some(seats.iter().map(|seat| seat.deck_source.clone()).collect()),
            simulator_revision_segments: setup
                .simulator_revision_segments
                .as_ref()
                .map(|segments| segments.iter().map(SimulatorRevisionSegmentDto::from).collect()),
            lazy_priority_seats: setup.lazy_priority_seats.clone(),
            seat_agents: {
                let agents: Vec<SeatAgentSettingsDto> = seats.iter().map(|seat| (&seat.agent).into()).collect();
                agents
                    .iter()
                    .any(|agent| agent.kind != SeatAgentKindDto::External || agent.startup_prompt.is_some())
                    .then_some(agents)
            },
        }
    }
}

impl TryFrom<GameSetupDto> for GameSetup {
    type Error = CoreError;

    fn try_from(setup: GameSetupDto) -> Result<Self, Self::Error> {
        fn per_seat<T>(field: &str, values: Option<Vec<T>>, seat_count: usize) -> Result<Option<Vec<T>>, CoreError> {
            match values {
                Some(values) if values.len() != seat_count => Err(CoreError::InvalidGameSetup {
                    reason: format!("{field} must have one entry per seat ({seat_count}), got {}", values.len()),
                }),
                values => Ok(values),
            }
        }

        let deck_count = setup.decks.len();
        let deck_names = per_seat("deck_names", setup.deck_names, deck_count)?;
        let player_names = per_seat("player_names", setup.player_names, deck_count)?;
        let greetings = per_seat("greetings", setup.greetings, deck_count)?;
        let deck_sources = per_seat("deck_sources", setup.deck_sources, deck_count)?;
        let seat_agents: Vec<SeatAgentSettings> = per_seat("seat_agents", setup.seat_agents, deck_count)?
            .unwrap_or_else(|| vec![SeatAgentSettingsDto::default(); deck_count])
            .into_iter()
            .map(|agent| SeatAgentSettings::from(agent).normalized())
            .collect::<Result<Vec<_>, CoreError>>()?;
        let mut silent = vec![false; deck_count];
        if let Some(indices) = setup.silent_seats {
            for index in indices {
                let Some(slot) = silent.get_mut(index) else {
                    return Err(CoreError::InvalidGameSetup {
                        reason: format!("silent seat {index} is out of range for {deck_count} seats"),
                    });
                };
                *slot = true;
            }
        }
        let seats = setup
            .decks
            .into_iter()
            .enumerate()
            .map(|(index, deck)| SeatSetup {
                deck,
                deck_name: deck_names.as_ref().map(|names| names[index].clone()),
                player_name: player_names.as_ref().map(|names| names[index].clone()),
                greeting: greetings.as_ref().map(|greetings| greetings[index].clone()),
                silent: silent[index],
                deck_source: deck_sources.as_ref().and_then(|sources| sources[index].clone()),
                agent: seat_agents[index].clone(),
            })
            .collect();
        let setup = Self {
            seats,
            base_seed: setup.base_seed,
            max_turns: setup.max_turns,
            message_timeout: setup.message_timeout_ms.map(Duration::milliseconds),
            action_timeout: setup.action_timeout_ms.map(Duration::milliseconds),
            table_talk: setup.table_talk.map(TableTalkMode::from),
            tts: setup.tts.map(NarrationSettings::from),
            priority_prompt_policy: setup.priority_prompt_policy.map(PriorityPromptPolicy::from),
            simulator_revision: setup.simulator_revision.map(SimulatorRevision::from),
            simulator_revision_segments: setup
                .simulator_revision_segments
                .map(|segments| segments.into_iter().map(SimulatorRevisionSegment::from).collect()),
            lazy_priority_seats: setup.lazy_priority_seats,
        };
        setup.revision_provenance()?;
        Ok(setup)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum GameActionPayloadDto {
    Priority { action_index: usize },
    PassUntil(PassUntilDto),
    Boolean(bool),
    Number(u32),
    Text(String),
    Objects(Vec<u64>),
    Options(Vec<usize>),
    Targets(Vec<TargetInputDto>),
    Attackers(Vec<AttackerInputDto>),
    Blockers(Vec<BlockerInputDto>),
    Distribution(Vec<DistributionInputDto>),
    Colors(Vec<String>),
    Counters(Vec<CounterAllocationInputDto>),
    Partition(Vec<u64>),
    Proliferate(ProliferateInputDto),
    ManaPayment(ManaPaymentInputDto),
}

impl From<&GameActionPayload> for GameActionPayloadDto {
    fn from(payload: &GameActionPayload) -> Self {
        match payload {
            GameActionPayload::Priority { action_index } => GameActionPayloadDto::Priority {
                action_index: *action_index,
            },
            GameActionPayload::PassUntil(until) => GameActionPayloadDto::PassUntil(PassUntilDto::from(*until)),
            GameActionPayload::Boolean(value) => GameActionPayloadDto::Boolean(*value),
            GameActionPayload::Number(value) => GameActionPayloadDto::Number(*value),
            GameActionPayload::Text(value) => GameActionPayloadDto::Text(value.clone()),
            GameActionPayload::Objects(objects) => {
                GameActionPayloadDto::Objects(objects.iter().map(|object| object.raw()).collect())
            }
            GameActionPayload::Options(options) => GameActionPayloadDto::Options(options.clone()),
            GameActionPayload::Targets(targets) => {
                GameActionPayloadDto::Targets(targets.iter().map(TargetInputDto::from).collect())
            }
            GameActionPayload::Attackers(attackers) => {
                GameActionPayloadDto::Attackers(attackers.iter().map(AttackerInputDto::from).collect())
            }
            GameActionPayload::Blockers(blockers) => {
                GameActionPayloadDto::Blockers(blockers.iter().map(BlockerInputDto::from).collect())
            }
            GameActionPayload::Distribution(distribution) => {
                GameActionPayloadDto::Distribution(distribution.iter().map(DistributionInputDto::from).collect())
            }
            GameActionPayload::Colors(colors) => GameActionPayloadDto::Colors(colors.clone()),
            GameActionPayload::Counters(counters) => {
                GameActionPayloadDto::Counters(counters.iter().map(CounterAllocationInputDto::from).collect())
            }
            GameActionPayload::Partition(objects) => {
                GameActionPayloadDto::Partition(objects.iter().map(|object| object.raw()).collect())
            }
            GameActionPayload::Proliferate(proliferate) => {
                GameActionPayloadDto::Proliferate(ProliferateInputDto::from(proliferate))
            }
            GameActionPayload::ManaPayment(payment) => GameActionPayloadDto::ManaPayment(ManaPaymentInputDto::from(payment)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PassUntilDto {
    PhaseEnd,
    TurnEnd,
    NextStackChange,
}

impl From<PassUntil> for PassUntilDto {
    fn from(until: PassUntil) -> Self {
        match until {
            PassUntil::PhaseEnd => PassUntilDto::PhaseEnd,
            PassUntil::TurnEnd => PassUntilDto::TurnEnd,
            PassUntil::NextStackChange => PassUntilDto::NextStackChange,
        }
    }
}

impl From<PassUntilDto> for PassUntil {
    fn from(until: PassUntilDto) -> Self {
        match until {
            PassUntilDto::PhaseEnd => PassUntil::PhaseEnd,
            PassUntilDto::TurnEnd => PassUntil::TurnEnd,
            PassUntilDto::NextStackChange => PassUntil::NextStackChange,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum TargetInputDto {
    Player { seat: usize },
    Object { object_id: u64 },
}

impl From<&TargetInput> for TargetInputDto {
    fn from(target: &TargetInput) -> Self {
        match target {
            TargetInput::Player { seat } => TargetInputDto::Player { seat: seat.index() },
            TargetInput::Object { object_id } => TargetInputDto::Object {
                object_id: object_id.raw(),
            },
        }
    }
}

impl From<TargetInputDto> for TargetInput {
    fn from(target: TargetInputDto) -> Self {
        match target {
            TargetInputDto::Player { seat } => TargetInput::Player {
                seat: SeatId::from_index(seat),
            },
            TargetInputDto::Object { object_id } => TargetInput::Object {
                object_id: GameObjectId::from_raw(object_id),
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum AttackTargetInputDto {
    Player { seat: usize },
    Planeswalker { object_id: u64 },
    Battle { object_id: u64 },
}

impl From<&AttackTargetInput> for AttackTargetInputDto {
    fn from(target: &AttackTargetInput) -> Self {
        match target {
            AttackTargetInput::Player { seat } => AttackTargetInputDto::Player { seat: seat.index() },
            AttackTargetInput::Planeswalker { object_id } => AttackTargetInputDto::Planeswalker {
                object_id: object_id.raw(),
            },
            AttackTargetInput::Battle { object_id } => AttackTargetInputDto::Battle {
                object_id: object_id.raw(),
            },
        }
    }
}

impl From<AttackTargetInputDto> for AttackTargetInput {
    fn from(target: AttackTargetInputDto) -> Self {
        match target {
            AttackTargetInputDto::Player { seat } => AttackTargetInput::Player {
                seat: SeatId::from_index(seat),
            },
            AttackTargetInputDto::Planeswalker { object_id } => AttackTargetInput::Planeswalker {
                object_id: GameObjectId::from_raw(object_id),
            },
            AttackTargetInputDto::Battle { object_id } => AttackTargetInput::Battle {
                object_id: GameObjectId::from_raw(object_id),
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttackerInputDto {
    pub creature: u64,
    pub target: AttackTargetInputDto,
}

impl From<&AttackerInput> for AttackerInputDto {
    fn from(attacker: &AttackerInput) -> Self {
        Self {
            creature: attacker.creature.raw(),
            target: AttackTargetInputDto::from(&attacker.target),
        }
    }
}

impl From<AttackerInputDto> for AttackerInput {
    fn from(attacker: AttackerInputDto) -> Self {
        Self {
            creature: GameObjectId::from_raw(attacker.creature),
            target: AttackTargetInput::from(attacker.target),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BlockerInputDto {
    pub blocker: u64,
    pub attacker: u64,
}

impl From<&BlockerInput> for BlockerInputDto {
    fn from(blocker: &BlockerInput) -> Self {
        Self {
            blocker: blocker.blocker.raw(),
            attacker: blocker.attacker.raw(),
        }
    }
}

impl From<BlockerInputDto> for BlockerInput {
    fn from(blocker: BlockerInputDto) -> Self {
        Self {
            blocker: GameObjectId::from_raw(blocker.blocker),
            attacker: GameObjectId::from_raw(blocker.attacker),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DistributionInputDto {
    pub target: TargetInputDto,
    pub amount: u32,
}

impl From<&DistributionInput> for DistributionInputDto {
    fn from(distribution: &DistributionInput) -> Self {
        Self {
            target: TargetInputDto::from(&distribution.target),
            amount: distribution.amount,
        }
    }
}

impl From<DistributionInputDto> for DistributionInput {
    fn from(distribution: DistributionInputDto) -> Self {
        Self {
            target: TargetInput::from(distribution.target),
            amount: distribution.amount,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CounterAllocationInputDto {
    pub index: usize,
    pub count: u32,
}

impl From<&CounterAllocationInput> for CounterAllocationInputDto {
    fn from(counter: &CounterAllocationInput) -> Self {
        Self {
            index: counter.index,
            count: counter.count,
        }
    }
}

impl From<CounterAllocationInputDto> for CounterAllocationInput {
    fn from(counter: CounterAllocationInputDto) -> Self {
        Self {
            index: counter.index,
            count: counter.count,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProliferateInputDto {
    pub permanents: Vec<u64>,
    pub players: Vec<usize>,
}

impl From<&ProliferateInput> for ProliferateInputDto {
    fn from(proliferate: &ProliferateInput) -> Self {
        Self {
            permanents: proliferate.permanents.iter().map(|object| object.raw()).collect(),
            players: proliferate.players.iter().map(|seat| seat.index()).collect(),
        }
    }
}

impl From<ProliferateInputDto> for ProliferateInput {
    fn from(proliferate: ProliferateInputDto) -> Self {
        Self {
            permanents: proliferate.permanents.into_iter().map(GameObjectId::from_raw).collect(),
            players: proliferate.players.into_iter().map(SeatId::from_index).collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ManaPaymentActionDto {
    Confirm,
    Cancel,
    Activate,
    Auto,
}

impl From<ManaPaymentAction> for ManaPaymentActionDto {
    fn from(action: ManaPaymentAction) -> Self {
        match action {
            ManaPaymentAction::Confirm => ManaPaymentActionDto::Confirm,
            ManaPaymentAction::Cancel => ManaPaymentActionDto::Cancel,
            ManaPaymentAction::Activate => ManaPaymentActionDto::Activate,
            ManaPaymentAction::Auto => ManaPaymentActionDto::Auto,
        }
    }
}

impl From<ManaPaymentActionDto> for ManaPaymentAction {
    fn from(action: ManaPaymentActionDto) -> Self {
        match action {
            ManaPaymentActionDto::Confirm => ManaPaymentAction::Confirm,
            ManaPaymentActionDto::Cancel => ManaPaymentAction::Cancel,
            ManaPaymentActionDto::Activate => ManaPaymentAction::Activate,
            ManaPaymentActionDto::Auto => ManaPaymentAction::Auto,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ManaPaymentInputDto {
    pub action: ManaPaymentActionDto,
    pub source: Option<u64>,
    pub ability_index: Option<usize>,
}

impl From<&ManaPaymentInput> for ManaPaymentInputDto {
    fn from(payment: &ManaPaymentInput) -> Self {
        Self {
            action: ManaPaymentActionDto::from(payment.action),
            source: payment.source.map(|object| object.raw()),
            ability_index: payment.ability_index,
        }
    }
}

impl From<ManaPaymentInputDto> for ManaPaymentInput {
    fn from(payment: ManaPaymentInputDto) -> Self {
        Self {
            action: ManaPaymentAction::from(payment.action),
            source: payment.source.map(GameObjectId::from_raw),
            ability_index: payment.ability_index,
        }
    }
}

impl TryFrom<GameActionPayloadDto> for GameActionPayload {
    type Error = CoreError;

    fn try_from(payload: GameActionPayloadDto) -> Result<Self, Self::Error> {
        Ok(match payload {
            GameActionPayloadDto::Priority { action_index } => GameActionPayload::Priority { action_index },
            GameActionPayloadDto::PassUntil(until) => GameActionPayload::PassUntil(until.into()),
            GameActionPayloadDto::Boolean(value) => GameActionPayload::Boolean(value),
            GameActionPayloadDto::Number(value) => GameActionPayload::Number(value),
            GameActionPayloadDto::Text(value) => GameActionPayload::Text(value),
            GameActionPayloadDto::Objects(objects) => {
                GameActionPayload::Objects(objects.into_iter().map(GameObjectId::from_raw).collect())
            }
            GameActionPayloadDto::Options(options) => GameActionPayload::Options(options),
            GameActionPayloadDto::Targets(targets) => {
                GameActionPayload::Targets(targets.into_iter().map(TargetInput::from).collect())
            }
            GameActionPayloadDto::Attackers(attackers) => {
                GameActionPayload::Attackers(attackers.into_iter().map(AttackerInput::from).collect())
            }
            GameActionPayloadDto::Blockers(blockers) => {
                GameActionPayload::Blockers(blockers.into_iter().map(BlockerInput::from).collect())
            }
            GameActionPayloadDto::Distribution(distribution) => {
                GameActionPayload::Distribution(distribution.into_iter().map(DistributionInput::from).collect())
            }
            GameActionPayloadDto::Colors(colors) => GameActionPayload::Colors(colors),
            GameActionPayloadDto::Counters(counters) => {
                GameActionPayload::Counters(counters.into_iter().map(CounterAllocationInput::from).collect())
            }
            GameActionPayloadDto::Partition(objects) => {
                GameActionPayload::Partition(objects.into_iter().map(GameObjectId::from_raw).collect())
            }
            GameActionPayloadDto::Proliferate(proliferate) => GameActionPayload::Proliferate(ProliferateInput::from(proliferate)),
            GameActionPayloadDto::ManaPayment(payment) => GameActionPayload::ManaPayment(ManaPaymentInput::from(payment)),
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameHistoryEventDto {
    #[serde(default)]
    pub round: u32,
    pub turn: u32,
    pub phase: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub category: Option<HistoryEventCategory>,
    pub actor: Option<usize>,
    pub object: Option<String>,
    pub source: Option<String>,
    pub summary: String,
    #[serde(default)]
    pub amount: Option<u32>,
    #[serde(default)]
    pub life: Option<i32>,
}

impl From<&GameHistoryEvent> for GameHistoryEventDto {
    fn from(event: &GameHistoryEvent) -> Self {
        Self {
            round: event.round,
            turn: event.turn,
            phase: event.phase.clone(),
            kind: event.kind.clone(),
            category: Some(event.category),
            actor: event.actor.map(SeatId::index),
            object: event.object.clone(),
            source: event.source.clone(),
            summary: event.summary.clone(),
            amount: event.amount,
            life: event.life,
        }
    }
}

impl From<GameHistoryEventDto> for GameHistoryEvent {
    fn from(event: GameHistoryEventDto) -> Self {
        let category = event
            .category
            .unwrap_or_else(|| HistoryEventCategory::from_legacy_kind(&event.kind));
        Self {
            round: event.round,
            turn: event.turn,
            phase: event.phase,
            kind: event.kind,
            category,
            actor: event.actor.map(SeatId::from_index),
            object: event.object,
            source: event.source,
            summary: event.summary,
            amount: event.amount,
            life: event.life,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThoughtRecordedDto {
    pub thought_id: u64,
    pub seat: usize,
    pub text: String,
    pub created_at: DateTime<Utc>,
}

impl From<&ThoughtRecorded> for ThoughtRecordedDto {
    fn from(thought: &ThoughtRecorded) -> Self {
        Self {
            thought_id: thought.thought_id.raw(),
            seat: thought.seat.index(),
            text: thought.text.clone(),
            created_at: thought.created_at,
        }
    }
}

impl From<ThoughtRecordedDto> for ThoughtRecorded {
    fn from(thought: ThoughtRecordedDto) -> Self {
        Self {
            thought_id: ThoughtId::from_raw(thought.thought_id),
            seat: SeatId::from_index(thought.seat),
            text: thought.text,
            created_at: thought.created_at,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum HistoryPayloadDto {
    Game(GameHistoryEventDto),
    ThoughtRecorded(ThoughtRecordedDto),
}

impl From<&HistoryPayload> for HistoryPayloadDto {
    fn from(payload: &HistoryPayload) -> Self {
        match payload {
            HistoryPayload::Game(event) => HistoryPayloadDto::Game(GameHistoryEventDto::from(event)),
            HistoryPayload::ThoughtRecorded(thought) => HistoryPayloadDto::ThoughtRecorded(ThoughtRecordedDto::from(thought)),
        }
    }
}

impl From<HistoryPayloadDto> for HistoryPayload {
    fn from(payload: HistoryPayloadDto) -> Self {
        match payload {
            HistoryPayloadDto::Game(event) => HistoryPayload::Game(GameHistoryEvent::from(event)),
            HistoryPayloadDto::ThoughtRecorded(thought) => HistoryPayload::ThoughtRecorded(ThoughtRecorded::from(thought)),
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;

    fn round_trip_payload(payload: GameActionPayload) {
        let serialized = serde_json::to_string(&GameActionPayloadDto::from(&payload)).unwrap();
        let dto: GameActionPayloadDto = serde_json::from_str(&serialized).unwrap();
        assert_eq!(GameActionPayload::try_from(dto).unwrap(), payload);
    }

    #[test]
    fn action_payload_dto_round_trips_every_kind() {
        let object = GameObjectId::from_raw;
        let seat = SeatId::from_index;
        for payload in [
            GameActionPayload::Priority { action_index: 3 },
            GameActionPayload::PassUntil(PassUntil::NextStackChange),
            GameActionPayload::Boolean(true),
            GameActionPayload::Number(7),
            GameActionPayload::Text("Sol Ring".to_owned()),
            GameActionPayload::Objects(vec![object(1), object(2)]),
            GameActionPayload::Options(vec![0, 2]),
            GameActionPayload::Targets(vec![
                TargetInput::Player { seat: seat(1) },
                TargetInput::Object { object_id: object(6) },
            ]),
            GameActionPayload::Attackers(vec![
                AttackerInput {
                    creature: object(4),
                    target: AttackTargetInput::Player { seat: seat(2) },
                },
                AttackerInput {
                    creature: object(5),
                    target: AttackTargetInput::Planeswalker { object_id: object(8) },
                },
                AttackerInput {
                    creature: object(6),
                    target: AttackTargetInput::Battle { object_id: object(9) },
                },
            ]),
            GameActionPayload::Blockers(vec![BlockerInput {
                blocker: object(1),
                attacker: object(2),
            }]),
            GameActionPayload::Distribution(vec![DistributionInput {
                target: TargetInput::Player { seat: seat(0) },
                amount: 3,
            }]),
            GameActionPayload::Colors(vec!["R".to_owned()]),
            GameActionPayload::Counters(vec![CounterAllocationInput { index: 2, count: 4 }]),
            GameActionPayload::Partition(vec![object(3), object(4)]),
            GameActionPayload::Proliferate(ProliferateInput {
                permanents: vec![object(5)],
                players: vec![seat(1)],
            }),
            GameActionPayload::ManaPayment(ManaPaymentInput {
                action: ManaPaymentAction::Cancel,
                source: Some(object(7)),
                ability_index: Some(2),
            }),
        ] {
            round_trip_payload(payload);
        }
    }

    #[test]
    fn game_record_and_history_dtos_round_trip() {
        let now = Utc::now();
        let game_id = GameId::new();
        let seat = SeatId::from_index(0);
        let metadata = GameMetadata {
            game_id,
            terminal: Some(GameTerminal::Finished {
                outcome: GameOutcome::Winner {
                    seat,
                    reason: "damage".to_owned(),
                },
            }),
            round: 1,
            turn: 4,
            phase: "main_1".to_owned(),
            step: Some("precombat_main".to_owned()),
            active_seat: Some(seat),
            priority_seat: Some(seat),
            pending_seat: None,
            seats: vec![SeatMetadata {
                seat,
                player_name: "player".to_owned(),
                deck_name: "deck".to_owned(),
                commanders: vec!["Isamaru, Hound of Konda".to_owned()],
            }],
            created_at: now,
            updated_at: now,
        };
        let metadata_json = serde_json::to_string(&GameMetadataDto::from(&metadata)).unwrap();
        let metadata_dto: GameMetadataDto = serde_json::from_str(&metadata_json).unwrap();
        assert_eq!(GameMetadata::try_from(metadata_dto).unwrap(), metadata);

        let inconsistent: GameMetadataDto = serde_json::from_value(serde_json::json!({
            "game_id": game_id.to_string(),
            "status": "Finished",
            "round": 0,
            "turn": 0,
            "phase": "",
            "step": null,
            "active_seat": null,
            "priority_seat": null,
            "pending_seat": null,
            "seats": [],
            "outcome": null,
            "error": "boom",
            "created_at": now,
            "updated_at": now,
        }))
        .unwrap();
        assert!(GameMetadata::try_from(inconsistent).is_err());

        let setup = GameSetup {
            seats: vec![SeatSetup {
                deck: "1 Isamaru, Hound of Konda".to_owned(),
                deck_name: Some("Isamaru".to_owned()),
                player_name: Some("player".to_owned()),
                greeting: Some("hello".to_owned()),
                silent: true,
                deck_source: None,
                agent: SeatAgentSettings {
                    kind: SeatAgentKind::Integrated,
                    startup_prompt: Some("play control".to_owned()),
                },
            }],
            base_seed: Some(7),
            max_turns: Some(20),
            message_timeout: Some(Duration::milliseconds(1500)),
            action_timeout: Some(Duration::seconds(120)),
            table_talk: Some(TableTalkMode::RoundBoundary),
            tts: Some(NarrationSettings::Enabled {
                speed: Some(1.25),
                instructions: Some("measured".to_owned()),
            }),
            priority_prompt_policy: Some(PriorityPromptPolicy::SkipEmptyStackPasses),
            simulator_revision: Some(SimulatorRevision::BoundedMenuV1),
            simulator_revision_segments: None,
            lazy_priority_seats: None,
        };
        let setup_json = serde_json::to_string(&GameSetupDto::from(&setup)).unwrap();
        let setup_dto: GameSetupDto = serde_json::from_str(&setup_json).unwrap();
        assert_eq!(GameSetup::try_from(setup_dto).unwrap(), setup);

        let mismatched_setup: GameSetupDto = serde_json::from_str(r#"{"decks":["a","b"],"player_names":["only one"]}"#).unwrap();
        assert!(GameSetup::try_from(mismatched_setup).is_err());

        let legacy_dto: GameSetupDto = serde_json::from_str(r#"{"decks":["1 Isamaru, Hound of Konda"]}"#).unwrap();
        assert_eq!(legacy_dto.priority_prompt_policy, None);
        let legacy_setup = GameSetup::try_from(legacy_dto).unwrap();
        assert_eq!(legacy_setup.resolved_priority_prompt_policy(), PriorityPromptPolicy::Legacy);
        assert_eq!(legacy_setup.resolved_simulator_revision(), SimulatorRevision::LegacyV1);

        let partial_dto: GameSetupDto =
            serde_json::from_str(r#"{"decks":["1 Isamaru, Hound of Konda"],"simulator_revision":"pacing_v1"}"#).unwrap();
        assert!(GameSetup::try_from(partial_dto).is_err());

        for payload in [
            HistoryPayload::Game(GameHistoryEvent {
                round: 1,
                turn: 2,
                phase: Some("main_1".to_owned()),
                kind: "cast".to_owned(),
                category: HistoryEventCategory::Other,
                actor: Some(seat),
                object: Some("Sol Ring".to_owned()),
                source: Some("hand".to_owned()),
                summary: "cast Sol Ring".to_owned(),
                amount: None,
                life: None,
            }),
            HistoryPayload::ThoughtRecorded(ThoughtRecorded {
                thought_id: ThoughtId::from_raw(4),
                seat,
                text: "keep mana open".to_owned(),
                created_at: now,
            }),
        ] {
            let payload_json = serde_json::to_string(&HistoryPayloadDto::from(&payload)).unwrap();
            let payload_dto: HistoryPayloadDto = serde_json::from_str(&payload_json).unwrap();
            assert_eq!(HistoryPayload::from(payload_dto), payload);
        }
    }
}
