use chrono::{DateTime, Duration, Utc};

use crate::{error::CoreError, narration::NarrationSettings};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TableTalkMode {
    #[default]
    Off,
    TurnStart,
    RoundBoundary,
    SignificantEvent,
}

impl TableTalkMode {
    pub const fn label(self) -> &'static str {
        match self {
            TableTalkMode::Off => "off",
            TableTalkMode::TurnStart => "turn_start",
            TableTalkMode::RoundBoundary => "round_boundary",
            TableTalkMode::SignificantEvent => "significant_event",
        }
    }
}

/// How the engine bridge decides which priority windows to surface.
///
/// Changing prompt skipping changes which actions appear in the committed
/// action log, so it is persisted with the setup: existing games keep the
/// policy they were recorded under and replay cleanly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PriorityPromptPolicy {
    /// Ask on every priority window the engine offers (pre-skip behavior).
    #[default]
    Legacy,
    /// Skip non-active empty-stack windows outside combat/ending, collapse
    /// identical consecutive empty-stack prompts after a pass, and drop
    /// actions whose payment is not proven.
    SkipEmptyStackPasses,
}

impl PriorityPromptPolicy {
    pub const CURRENT: Self = Self::SkipEmptyStackPasses;

    pub const fn label(self) -> &'static str {
        match self {
            PriorityPromptPolicy::Legacy => "legacy",
            PriorityPromptPolicy::SkipEmptyStackPasses => "skip_empty_stack_passes",
        }
    }

    pub fn parse(label: &str) -> Option<Self> {
        match label {
            "legacy" => Some(PriorityPromptPolicy::Legacy),
            "skip_empty_stack_passes" => Some(PriorityPromptPolicy::SkipEmptyStackPasses),
            _ => None,
        }
    }
}

/// Behavioral revision of the simulator decision bridge that produced committed
/// actions.
///
/// Replay uses the revision recorded with each action to emulate the bridge
/// behavior that produced it instead of assuming current prompt/auto-resolve
/// behavior. Bump this whenever a bridge change would change which decisions
/// are surfaced or auto-resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrioritySkipRuleSet {
    Disabled,
    SkipPolicyV1,
    Expanded,
    ExpandedWithTriggerBatch,
}

/// Single capability table for a bridge revision so prompt skipping, proven
/// offers, auto-resolution, and delivery policies cannot drift apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimulatorRevisionProfile {
    pub bounded_menu: bool,
    pub proven_offers: bool,
    pub auto_resolves_single_answer: bool,
    pub auto_passes: bool,
    pub qa_fixes: bool,
    pub skip_rules: PrioritySkipRuleSet,
    /// Run the pregame mulligan coordinator (opening-hand keep/mulligan and
    /// London bottoming decisions) before the first turn.
    pub pregame_mulligan: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum SimulatorRevision {
    /// Original bridge: prompt every surfaceable decision; no skip policy;
    /// no single-answer auto-resolution.
    #[default]
    LegacyV1,
    /// `49858c9`: `PriorityPromptPolicy` with the first skip rules, still no
    /// single-answer auto-resolution.
    SkipPolicyV1,
    /// `9ca11ce`+: single-answer auto-resolution, expanded skip rules, and
    /// `pass_until` auto-pass windows.
    AutoResolveV1,
    /// `AutoResolveV1` plus Ironsmith bounded priority-menu analysis (with a
    /// proof budget) instead of exact payment proof search. Exact menus can
    /// stall for seconds on a fresh main phase with an unaffordable commander
    /// or spell, so new games use the bounded menu while older logs replay
    /// under the revision that produced their action indexes.
    BoundedMenuV1,
    /// `BoundedMenuV1` plus the QA fixes: never prompt eliminated seats, filter
    /// stale object candidates, answer repeated identical optional triggers in
    /// one prompt, skip non-active seats during an active-player trigger batch,
    /// and emit an auto-resolved declaration note when blockers are auto-skipped.
    QaFixesV1,
    /// `QaFixesV1` plus pacing tuning: only offer priority actions whose payment
    /// was proven, so phantom unaffordable casts/activations stop waking seats.
    PacingV1,
    /// `PacingV1` plus the pregame mulligan coordinator: every seat gets a
    /// keep/mulligan decision before turn one and bottoms cards per the London
    /// mulligan (first mulligan free under Commander rules). Older revisions
    /// keep the historical auto-keep behavior so persisted games replay cleanly.
    MulliganV1,
}

impl SimulatorRevision {
    pub const CURRENT: Self = Self::MulliganV1;
    pub const ALL: [Self; 7] = [
        Self::LegacyV1,
        Self::SkipPolicyV1,
        Self::AutoResolveV1,
        Self::BoundedMenuV1,
        Self::QaFixesV1,
        Self::PacingV1,
        Self::MulliganV1,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            SimulatorRevision::LegacyV1 => "legacy_v1",
            SimulatorRevision::SkipPolicyV1 => "skip_policy_v1",
            SimulatorRevision::AutoResolveV1 => "auto_resolve_v1",
            SimulatorRevision::BoundedMenuV1 => "bounded_menu_v1",
            SimulatorRevision::QaFixesV1 => "qa_fixes_v1",
            SimulatorRevision::PacingV1 => "pacing_v1",
            SimulatorRevision::MulliganV1 => "mulligan_v1",
        }
    }

    pub fn parse(label: &str) -> Option<Self> {
        match label {
            "legacy_v1" => Some(SimulatorRevision::LegacyV1),
            "skip_policy_v1" => Some(SimulatorRevision::SkipPolicyV1),
            "auto_resolve_v1" => Some(SimulatorRevision::AutoResolveV1),
            "bounded_menu_v1" => Some(SimulatorRevision::BoundedMenuV1),
            "qa_fixes_v1" => Some(SimulatorRevision::QaFixesV1),
            "pacing_v1" => Some(SimulatorRevision::PacingV1),
            "mulligan_v1" => Some(SimulatorRevision::MulliganV1),
            _ => None,
        }
    }

    pub const fn profile(self) -> SimulatorRevisionProfile {
        match self {
            SimulatorRevision::LegacyV1 => SimulatorRevisionProfile {
                bounded_menu: false,
                proven_offers: false,
                auto_resolves_single_answer: false,
                auto_passes: false,
                qa_fixes: false,
                skip_rules: PrioritySkipRuleSet::Disabled,
                pregame_mulligan: false,
            },
            SimulatorRevision::SkipPolicyV1 => SimulatorRevisionProfile {
                bounded_menu: false,
                proven_offers: false,
                auto_resolves_single_answer: false,
                auto_passes: false,
                qa_fixes: false,
                skip_rules: PrioritySkipRuleSet::SkipPolicyV1,
                pregame_mulligan: false,
            },
            SimulatorRevision::AutoResolveV1 => SimulatorRevisionProfile {
                bounded_menu: false,
                proven_offers: false,
                auto_resolves_single_answer: true,
                auto_passes: true,
                qa_fixes: false,
                skip_rules: PrioritySkipRuleSet::Expanded,
                pregame_mulligan: false,
            },
            SimulatorRevision::BoundedMenuV1 => SimulatorRevisionProfile {
                bounded_menu: true,
                proven_offers: false,
                auto_resolves_single_answer: true,
                auto_passes: true,
                qa_fixes: false,
                skip_rules: PrioritySkipRuleSet::Expanded,
                pregame_mulligan: false,
            },
            SimulatorRevision::QaFixesV1 => SimulatorRevisionProfile {
                bounded_menu: true,
                proven_offers: false,
                auto_resolves_single_answer: true,
                auto_passes: true,
                qa_fixes: true,
                skip_rules: PrioritySkipRuleSet::ExpandedWithTriggerBatch,
                pregame_mulligan: false,
            },
            SimulatorRevision::PacingV1 => SimulatorRevisionProfile {
                bounded_menu: true,
                proven_offers: true,
                auto_resolves_single_answer: true,
                auto_passes: true,
                qa_fixes: true,
                skip_rules: PrioritySkipRuleSet::ExpandedWithTriggerBatch,
                pregame_mulligan: false,
            },
            SimulatorRevision::MulliganV1 => SimulatorRevisionProfile {
                bounded_menu: true,
                proven_offers: true,
                auto_resolves_single_answer: true,
                auto_passes: true,
                qa_fixes: true,
                skip_rules: PrioritySkipRuleSet::ExpandedWithTriggerBatch,
                pregame_mulligan: true,
            },
        }
    }

    pub const fn uses_bounded_menu(self) -> bool { self.profile().bounded_menu }

    pub const fn uses_qa_fixes(self) -> bool { self.profile().qa_fixes }

    pub const fn uses_proven_offers(self) -> bool { self.profile().proven_offers }

    pub const fn uses_auto_passes(self) -> bool { self.profile().auto_passes }

    pub const fn auto_resolves_single_answer(self) -> bool { self.profile().auto_resolves_single_answer }

    pub const fn uses_pregame_mulligan(self) -> bool { self.profile().pregame_mulligan }
}

impl std::fmt::Display for SimulatorRevision {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { formatter.write_str(self.label()) }
}

impl std::str::FromStr for SimulatorRevision {
    type Err = String;

    fn from_str(label: &str) -> Result<Self, Self::Err> {
        Self::parse(label).ok_or_else(|| format!("unknown simulator revision '{label}'"))
    }
}

/// Closed revision/policy provenance for a persisted setup. Legacy setups may
/// carry only the historical prompt policy (or neither field); versioned setups
/// must carry both values together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevisionProvenance {
    Legacy {
        priority_prompt_policy: PriorityPromptPolicy,
    },
    Versioned {
        simulator_revision: SimulatorRevision,
        priority_prompt_policy: PriorityPromptPolicy,
    },
}

impl RevisionProvenance {
    pub const fn simulator_revision(self) -> SimulatorRevision {
        match self {
            RevisionProvenance::Legacy { priority_prompt_policy } => match priority_prompt_policy {
                PriorityPromptPolicy::Legacy => SimulatorRevision::LegacyV1,
                PriorityPromptPolicy::SkipEmptyStackPasses => SimulatorRevision::AutoResolveV1,
            },
            RevisionProvenance::Versioned { simulator_revision, .. } => simulator_revision,
        }
    }

    pub const fn priority_prompt_policy(self) -> PriorityPromptPolicy {
        match self {
            RevisionProvenance::Legacy { priority_prompt_policy } => priority_prompt_policy,
            RevisionProvenance::Versioned {
                priority_prompt_policy, ..
            } => priority_prompt_policy,
        }
    }
}

/// Maximum length (in characters) of a per-seat integrated agent startup prompt.
pub const SEAT_STARTUP_PROMPT_MAX_CHARS: usize = 2000;

/// Who plays a seat: an external client/human (default) or a server-managed
/// integrated agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SeatAgentKind {
    #[default]
    External,
    Integrated,
}

/// Per-seat integrated agent configuration. Only integrated seats use
/// `startup_prompt`; external seats normalize it away.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeatAgentSettings {
    pub kind: SeatAgentKind,
    pub startup_prompt: Option<String>,
}

impl SeatAgentSettings {
    pub fn normalized(self) -> Result<Self, CoreError> {
        let startup_prompt = self
            .startup_prompt
            .map(|prompt| prompt.trim().to_owned())
            .filter(|prompt| !prompt.is_empty());
        if self.kind != SeatAgentKind::Integrated {
            return Ok(Self {
                kind: self.kind,
                startup_prompt: None,
            });
        }
        if let Some(prompt) = &startup_prompt
            && prompt.chars().count() > SEAT_STARTUP_PROMPT_MAX_CHARS
        {
            return Err(CoreError::InvalidGameSetup {
                reason: format!("startup_prompt exceeds {SEAT_STARTUP_PROMPT_MAX_CHARS} characters"),
            });
        }
        Ok(Self {
            kind: self.kind,
            startup_prompt,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatSetup {
    /// Deck input for this seat: raw decklist text, a file path, or a deck URL.
    pub deck: String,
    /// Display name override; falls back to the deck's suggested name.
    pub deck_name: Option<String>,
    /// Player name override; falls back to `Seat N`.
    pub player_name: Option<String>,
    /// Optional opening message for this seat.
    pub greeting: Option<String>,
    /// Seats that should never be woken for message-priority turns; the server
    /// auto-passes them instead.
    pub silent: bool,
    /// Original deck input source when the deck was imported from a URL or
    /// readable file (`None` for inline decklists). Kept for archive export
    /// because `deck` stores the resolved canonical decklist.
    pub deck_source: Option<String>,
    /// Whether this seat is played by an external client or a server-managed
    /// integrated agent, plus the optional integrated startup prompt.
    pub agent: SeatAgentSettings,
}

impl SeatSetup {
    pub fn new(deck: impl Into<String>) -> Self {
        Self {
            deck: deck.into(),
            deck_name: None,
            player_name: None,
            greeting: None,
            silent: false,
            deck_source: None,
            agent: SeatAgentSettings::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameSetup {
    pub seats: Vec<SeatSetup>,
    pub base_seed: Option<u64>,
    pub max_turns: Option<u32>,
    pub message_timeout: Option<Duration>,
    /// Deadline for a seat to answer a pending game action; `None` uses the
    /// service default, and a zero duration disables the timer.
    pub action_timeout: Option<Duration>,
    /// When the server opens message priority windows on its own.
    pub table_talk: Option<TableTalkMode>,
    /// Per-game text-to-speech narration configuration; `None` uses the server
    /// default (enabled with server default speed/instructions).
    pub tts: Option<NarrationSettings>,
    /// Priority prompt policy for this game; `None` on old persisted setups
    /// means `Legacy`.
    pub priority_prompt_policy: Option<PriorityPromptPolicy>,
    /// Simulator bridge revision for games created by this build; `None` on
    /// old persisted setups is inferred from `priority_prompt_policy`.
    pub simulator_revision: Option<SimulatorRevision>,
    /// Explicit revision/profile segments for unversioned legacy action logs.
    /// Each segment applies from `from_action_index` (0-based committed action
    /// index) until the next segment.
    pub simulator_revision_segments: Option<Vec<SimulatorRevisionSegment>>,
    /// Seats whose client passes priority unless it is that seat's own main phase with an empty
    /// stack or another player controls the top of the stack. In windows where that pass cannot
    /// change how later prompts are shown (another player's turn with an empty stack, or the
    /// seat's own object on top of the stack), the engine passes for the seat without building
    /// its action menu, which is the costly part of a window. That needs a build with the
    /// `ironsmith-menu-skip` feature; other builds ignore this field and ask as usual. Lazy
    /// seats require a revision with auto passes (`SimulatorRevision::uses_auto_passes`).
    pub lazy_priority_seats: Option<Vec<usize>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimulatorRevisionSegment {
    pub from_action_index: usize,
    pub simulator_revision: SimulatorRevision,
    pub priority_prompt_policy: Option<PriorityPromptPolicy>,
}

/// Legacy action logs predate per-action revision tracking. These cutoffs map
/// unversioned actions to the bridge revision that was current when they were
/// committed during the pre-versioning dev session (commit times in UTC):
/// `49858c9` landed at 02:15:18Z and `9ca11ce` landed at 03:26:38Z.
const LEGACY_SKIP_POLICY_CUTOFF_UNIX: i64 = 1_797_732_918;
const LEGACY_AUTO_RESOLVE_CUTOFF_UNIX: i64 = 1_797_737_198;

impl GameSetup {
    /// Deck inputs safe to expose outside the admin export: only public URL
    /// sources survive; local file paths and other private values become `None`.
    pub fn public_deck_sources(&self) -> Vec<Option<String>> {
        self.seats
            .iter()
            .map(|seat| {
                let trimmed = seat.deck_source.clone()?.trim().to_owned();
                let lower = trimmed.to_ascii_lowercase();
                (lower.starts_with("http://") || lower.starts_with("https://")).then_some(trimmed)
            })
            .collect()
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        let seat_count = self.seats.len();
        if !(2..=4).contains(&seat_count) {
            return Err(CoreError::InvalidGameSetup {
                reason: format!("expected 2 to 4 decks, got {seat_count}"),
            });
        }
        self.revision_provenance()?;
        if self.message_timeout.is_some_and(|timeout| timeout <= Duration::zero()) {
            return Err(CoreError::InvalidGameSetup {
                reason: "message_timeout must be positive".to_owned(),
            });
        }
        if self.action_timeout.is_some_and(|timeout| timeout < Duration::zero()) {
            return Err(CoreError::InvalidGameSetup {
                reason: "action_timeout must not be negative".to_owned(),
            });
        }
        if let Some(tts) = &self.tts {
            tts.validate()?;
        }
        for seat in &self.seats {
            seat.agent.clone().normalized()?;
        }
        Ok(())
    }

    pub fn revision_provenance(&self) -> Result<RevisionProvenance, CoreError> {
        match (self.simulator_revision, self.priority_prompt_policy) {
            (Some(simulator_revision), Some(priority_prompt_policy)) => Ok(RevisionProvenance::Versioned {
                simulator_revision,
                priority_prompt_policy,
            }),
            (Some(_), None) => Err(CoreError::InvalidGameSetup {
                reason: "simulator_revision requires priority_prompt_policy".to_owned(),
            }),
            (None, priority_prompt_policy) => Ok(RevisionProvenance::Legacy {
                priority_prompt_policy: priority_prompt_policy.unwrap_or_default(),
            }),
        }
    }

    pub fn resolved_priority_prompt_policy(&self) -> PriorityPromptPolicy {
        self.revision_provenance()
            .map(RevisionProvenance::priority_prompt_policy)
            .unwrap_or_else(|_| self.priority_prompt_policy.unwrap_or_default())
    }

    pub fn resolved_simulator_revision(&self) -> SimulatorRevision {
        self.revision_provenance()
            .map(RevisionProvenance::simulator_revision)
            .unwrap_or_else(|_| self.simulator_revision.unwrap_or_default())
    }

    /// Resolve the bridge revision and prompt policy for an unversioned legacy
    /// action. Explicit segments win; otherwise the pre-versioning dev cutoff
    /// schedule applies.
    pub fn resolve_legacy_action(
        &self,
        action_index: usize,
        committed_at: DateTime<Utc>,
    ) -> (SimulatorRevision, PriorityPromptPolicy) {
        if let Some(segments) = &self.simulator_revision_segments {
            if let Some(segment) = segments
                .iter()
                .filter(|segment| segment.from_action_index <= action_index)
                .max_by_key(|segment| segment.from_action_index)
            {
                let policy = segment
                    .priority_prompt_policy
                    .unwrap_or_else(|| match segment.simulator_revision {
                        SimulatorRevision::LegacyV1 => PriorityPromptPolicy::Legacy,
                        SimulatorRevision::SkipPolicyV1 => PriorityPromptPolicy::SkipEmptyStackPasses,
                        SimulatorRevision::AutoResolveV1
                        | SimulatorRevision::BoundedMenuV1
                        | SimulatorRevision::QaFixesV1
                        | SimulatorRevision::PacingV1
                        | SimulatorRevision::MulliganV1 => self.resolved_priority_prompt_policy(),
                    });
                return (segment.simulator_revision, policy);
            }
        }
        let unix = committed_at.timestamp();
        if unix < LEGACY_SKIP_POLICY_CUTOFF_UNIX {
            (SimulatorRevision::LegacyV1, PriorityPromptPolicy::Legacy)
        } else if unix < LEGACY_AUTO_RESOLVE_CUTOFF_UNIX {
            (SimulatorRevision::SkipPolicyV1, self.resolved_priority_prompt_policy())
        } else {
            (SimulatorRevision::AutoResolveV1, self.resolved_priority_prompt_policy())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy_setup(policy: Option<PriorityPromptPolicy>) -> GameSetup {
        GameSetup {
            seats: Vec::new(),
            base_seed: None,
            max_turns: None,
            message_timeout: None,
            action_timeout: None,
            table_talk: None,
            tts: None,
            priority_prompt_policy: policy,
            simulator_revision: None,
            simulator_revision_segments: None,
            lazy_priority_seats: None,
        }
    }

    fn at(raw: &str) -> DateTime<Utc> { DateTime::parse_from_rfc3339(raw).unwrap().with_timezone(&Utc) }

    #[test]
    fn legacy_unversioned_actions_use_explicit_revision_cutoffs() {
        let setup = legacy_setup(None);
        assert_eq!(
            setup.resolve_legacy_action(0, at("2026-12-20T01:08:45Z")),
            (SimulatorRevision::LegacyV1, PriorityPromptPolicy::Legacy)
        );
        assert_eq!(
            setup.resolve_legacy_action(243, at("2026-12-20T02:23:21Z")),
            (SimulatorRevision::SkipPolicyV1, PriorityPromptPolicy::Legacy)
        );
        assert_eq!(
            setup.resolve_legacy_action(532, at("2026-12-20T03:30:00Z")),
            (SimulatorRevision::AutoResolveV1, PriorityPromptPolicy::Legacy)
        );

        let skip_setup = legacy_setup(Some(PriorityPromptPolicy::SkipEmptyStackPasses));
        assert_eq!(
            skip_setup.resolve_legacy_action(243, at("2026-12-20T02:23:21Z")),
            (SimulatorRevision::SkipPolicyV1, PriorityPromptPolicy::SkipEmptyStackPasses)
        );
    }

    #[test]
    fn bounded_menu_revision_round_trips_and_keeps_legacy_cutoffs_old() {
        assert_eq!(SimulatorRevision::CURRENT, SimulatorRevision::MulliganV1);
        for revision in SimulatorRevision::ALL {
            assert_eq!(SimulatorRevision::parse(revision.label()), Some(revision));
        }
        assert!(SimulatorRevision::MulliganV1.uses_pregame_mulligan());
        assert!(!SimulatorRevision::PacingV1.uses_pregame_mulligan());
        assert!(SimulatorRevision::MulliganV1.uses_bounded_menu());
        assert!(SimulatorRevision::MulliganV1.uses_proven_offers());
        assert_eq!(
            SimulatorRevision::MulliganV1.profile().skip_rules,
            SimulatorRevision::PacingV1.profile().skip_rules
        );
        assert!(SimulatorRevision::BoundedMenuV1.uses_bounded_menu());
        assert!(SimulatorRevision::QaFixesV1.uses_bounded_menu());
        assert!(SimulatorRevision::PacingV1.uses_bounded_menu());
        assert!(SimulatorRevision::QaFixesV1.uses_qa_fixes());
        assert!(SimulatorRevision::PacingV1.uses_qa_fixes());
        assert!(!SimulatorRevision::BoundedMenuV1.uses_qa_fixes());
        assert!(SimulatorRevision::PacingV1.uses_proven_offers());
        assert!(!SimulatorRevision::QaFixesV1.uses_proven_offers());
        assert!(!SimulatorRevision::AutoResolveV1.uses_bounded_menu());
        assert!(!SimulatorRevision::LegacyV1.uses_auto_passes());
        assert!(!SimulatorRevision::SkipPolicyV1.uses_auto_passes());
        assert!(SimulatorRevision::AutoResolveV1.uses_auto_passes());
        assert!(SimulatorRevision::BoundedMenuV1.uses_auto_passes());
        assert!(SimulatorRevision::QaFixesV1.uses_auto_passes());
        assert!(SimulatorRevision::PacingV1.uses_auto_passes());
        assert!(!SimulatorRevision::LegacyV1.auto_resolves_single_answer());
        assert!(SimulatorRevision::AutoResolveV1.auto_resolves_single_answer());
        assert_eq!(
            SimulatorRevision::LegacyV1.profile().skip_rules,
            PrioritySkipRuleSet::Disabled
        );
        assert_eq!(
            SimulatorRevision::SkipPolicyV1.profile().skip_rules,
            PrioritySkipRuleSet::SkipPolicyV1
        );
        assert_eq!(
            SimulatorRevision::PacingV1.profile().skip_rules,
            PrioritySkipRuleSet::ExpandedWithTriggerBatch
        );

        let setup = legacy_setup(Some(PriorityPromptPolicy::SkipEmptyStackPasses));
        assert_eq!(setup.resolved_simulator_revision(), SimulatorRevision::AutoResolveV1);
        assert_eq!(
            setup.resolve_legacy_action(532, at("2026-12-20T03:30:00Z")),
            (SimulatorRevision::AutoResolveV1, PriorityPromptPolicy::SkipEmptyStackPasses)
        );
    }

    #[test]
    fn setup_validation_rejects_wrong_seat_counts_and_partial_provenance() {
        let mut setup = legacy_setup(None);
        setup.seats = vec![SeatSetup::new("deck"), SeatSetup::new("deck")];
        setup.revision_provenance().unwrap();
        setup.validate().unwrap();

        setup.seats.pop();
        match setup.validate() {
            Err(CoreError::InvalidGameSetup { .. }) => {}
            other => panic!("expected invalid setup, got {other:?}"),
        }
        setup.seats = vec![SeatSetup::new("deck"); 5];
        match setup.validate() {
            Err(CoreError::InvalidGameSetup { .. }) => {}
            other => panic!("expected invalid setup, got {other:?}"),
        }

        setup.simulator_revision = Some(SimulatorRevision::PacingV1);
        assert!(setup.revision_provenance().is_err());
        setup.priority_prompt_policy = Some(PriorityPromptPolicy::SkipEmptyStackPasses);
        assert_eq!(
            setup.revision_provenance().unwrap(),
            RevisionProvenance::Versioned {
                simulator_revision: SimulatorRevision::PacingV1,
                priority_prompt_policy: PriorityPromptPolicy::SkipEmptyStackPasses,
            }
        );
    }

    #[test]
    fn explicit_revision_segments_override_legacy_cutoffs() {
        let mut setup = legacy_setup(None);
        setup.simulator_revision_segments = Some(vec![
            SimulatorRevisionSegment {
                from_action_index: 0,
                simulator_revision: SimulatorRevision::LegacyV1,
                priority_prompt_policy: Some(PriorityPromptPolicy::Legacy),
            },
            SimulatorRevisionSegment {
                from_action_index: 10,
                simulator_revision: SimulatorRevision::SkipPolicyV1,
                priority_prompt_policy: None,
            },
        ]);
        assert_eq!(
            setup.resolve_legacy_action(9, at("2026-12-20T02:23:21Z")),
            (SimulatorRevision::LegacyV1, PriorityPromptPolicy::Legacy)
        );
        assert_eq!(
            setup.resolve_legacy_action(10, at("2026-12-20T02:23:21Z")),
            (SimulatorRevision::SkipPolicyV1, PriorityPromptPolicy::SkipEmptyStackPasses)
        );
    }
}
