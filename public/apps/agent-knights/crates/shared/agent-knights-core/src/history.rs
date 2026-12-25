use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    ids::{GameId, SeatId, ThoughtId, TimelineSeq},
    roles::ViewerRole,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thought {
    pub thought_id: ThoughtId,
    pub game_id: GameId,
    pub seat: SeatId,
    pub text: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThoughtPage {
    pub thoughts: Vec<Thought>,
    pub next: Option<ThoughtId>,
}

impl Thought {
    pub fn recorded(&self) -> ThoughtRecorded {
        ThoughtRecorded {
            thought_id: self.thought_id,
            seat: self.seat,
            text: self.text.clone(),
            created_at: self.created_at,
        }
    }

    pub fn timeline_event(&self) -> NewHistoryEvent {
        NewHistoryEvent::at_seat(self.created_at, self.seat, HistoryPayload::ThoughtRecorded(self.recorded()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThoughtRecorded {
    pub thought_id: ThoughtId,
    pub seat: SeatId,
    pub text: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventVisibility {
    Public,
    Seat(SeatId),
    FullOnly,
}

impl EventVisibility {
    pub fn is_visible_to(&self, role: ViewerRole, viewer_seat: Option<SeatId>) -> bool {
        match role {
            ViewerRole::Public => match self {
                EventVisibility::Public => true,
                EventVisibility::Seat(_) => false,
                EventVisibility::FullOnly => false,
            },
            ViewerRole::Seat => match self {
                EventVisibility::Public => true,
                EventVisibility::Seat(seat) => viewer_seat == Some(*seat),
                EventVisibility::FullOnly => false,
            },
            ViewerRole::Spectator => match self {
                EventVisibility::Public => true,
                EventVisibility::Seat(_) => true,
                EventVisibility::FullOnly => true,
            },
            ViewerRole::Admin => match self {
                EventVisibility::Public => true,
                EventVisibility::Seat(_) => true,
                EventVisibility::FullOnly => true,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryEventCategory {
    Spell,
    Ability,
    Land,
    Combat,
    Damage,
    Life,
    Permanent,
    Card,
    Counter,
    Target,
    Resource,
    Phase,
    Engine,
    Other,
}

impl HistoryEventCategory {
    /// Best-effort classification for history rows persisted before categories
    /// were recorded. Live events always use the exhaustive engine mapping.
    pub fn from_legacy_kind(kind: &str) -> Self {
        match kind {
            "SpellCast" | "SpellResolved" | "SpellCountered" | "SpellCopied" => Self::Spell,
            "AbilityActivated" | "AbilityTriggered" => Self::Ability,
            "LandPlayed" => Self::Land,
            "CreatureAttacked"
            | "CreatureAttackedAndUnblocked"
            | "CreatureBlocked"
            | "CreatureBecameBlocked"
            | "PlayerAttackDeclaration" => Self::Combat,
            "Damage" | "DamagePrevented" => Self::Damage,
            "LifeLoss" | "LifeGain" | "LifePaid" | "PlayerLosesGame" => Self::Life,
            "EnterBattlefield" | "ObjectLeavesGame" | "Destroy" | "Sacrifice" | "ControlChanged" | "TurnedFaceUp"
            | "Transformed" | "Converted" | "BecameMonstrous" | "Mutated" | "CreateTokens" => Self::Permanent,
            "Draw" | "CardsDrawn" | "Discard" | "CardDiscarded" | "CardMilled" | "CardRevealed" | "SearchLibrary" => Self::Card,
            "PutCounters" | "RemoveCounters" | "MoveCounters" | "CounterPlaced" => Self::Counter,
            "BecomesTargeted" => Self::Target,
            "BecomeTapped"
            | "BecomeUntapped"
            | "PermanentsUntapStep"
            | "PermanentTapped"
            | "PermanentUntapped"
            | "ManaAdded"
            | "ManaSpent"
            | "ManaLost" => Self::Resource,
            "BeginningOfUpkeep"
            | "BeginningOfDrawStep"
            | "BeginningOfEndStep"
            | "BeginningOfCleanupStep"
            | "BeginningOfCombat"
            | "EndOfCombat"
            | "BeginningOfPrecombatMainPhase"
            | "BeginningOfPostcombatMainPhase"
            | "BeginningOfDeclareAttackersStep" => Self::Phase,
            "ZoneChange"
            | "ShuffleLibrary"
            | "MarkersChanged"
            | "KeywordAction"
            | "StateTrigger"
            | "CharacteristicGained"
            | "ObjectBecameAttached"
            | "ObjectBecameUnattached"
            | "PermanentPhasedIn"
            | "PermanentPhasedOut"
            | "StackObjectAdded" => Self::Engine,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameHistoryEvent {
    pub round: u32,
    pub turn: u32,
    pub phase: Option<String>,
    pub kind: String,
    pub category: HistoryEventCategory,
    pub actor: Option<SeatId>,
    pub object: Option<String>,
    pub source: Option<String>,
    pub summary: String,
    /// Numeric amount carried by life/damage events when the engine exposes one.
    pub amount: Option<u32>,
    /// Affected player's life total after this event when derivable.
    pub life: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryPayload {
    Game(GameHistoryEvent),
    ThoughtRecorded(ThoughtRecorded),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewHistoryEvent {
    pub occurred_at: DateTime<Utc>,
    pub visibility: EventVisibility,
    pub payload: HistoryPayload,
}

impl NewHistoryEvent {
    pub fn new(occurred_at: DateTime<Utc>, visibility: EventVisibility, payload: HistoryPayload) -> Self {
        Self {
            occurred_at,
            visibility,
            payload,
        }
    }

    pub fn public(occurred_at: DateTime<Utc>, payload: HistoryPayload) -> Self {
        Self::new(occurred_at, EventVisibility::Public, payload)
    }

    pub fn at_seat(occurred_at: DateTime<Utc>, seat: SeatId, payload: HistoryPayload) -> Self {
        Self::new(occurred_at, EventVisibility::Seat(seat), payload)
    }

    pub fn full_only(occurred_at: DateTime<Utc>, payload: HistoryPayload) -> Self {
        Self::new(occurred_at, EventVisibility::FullOnly, payload)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEvent {
    pub seq: TimelineSeq,
    pub occurred_at: DateTime<Utc>,
    pub visibility: EventVisibility,
    pub payload: HistoryPayload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryPage {
    pub events: Vec<HistoryEvent>,
    pub total: usize,
    pub next_offset: Option<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game_payload() -> HistoryPayload {
        HistoryPayload::Game(GameHistoryEvent {
            round: 1,
            turn: 1,
            phase: None,
            kind: "note".to_owned(),
            category: HistoryEventCategory::Other,
            actor: None,
            object: None,
            source: None,
            summary: "note".to_owned(),
            amount: None,
            life: None,
        })
    }

    fn thought_payload() -> HistoryPayload {
        HistoryPayload::ThoughtRecorded(ThoughtRecorded {
            thought_id: ThoughtId::from_raw(1),
            seat: SeatId::from_index(1),
            text: "secret".to_owned(),
            created_at: Utc::now(),
        })
    }

    #[test]
    fn legacy_kind_categories_cover_known_and_unknown_kinds() {
        assert_eq!(
            HistoryEventCategory::from_legacy_kind("SpellCast"),
            HistoryEventCategory::Spell
        );
        assert_eq!(
            HistoryEventCategory::from_legacy_kind("ManaAdded"),
            HistoryEventCategory::Resource
        );
        assert_eq!(
            HistoryEventCategory::from_legacy_kind("BeginningOfCombat"),
            HistoryEventCategory::Phase
        );
        assert_eq!(
            HistoryEventCategory::from_legacy_kind("StackObjectAdded"),
            HistoryEventCategory::Engine
        );
        assert_eq!(
            HistoryEventCategory::from_legacy_kind("FutureUnknownKind"),
            HistoryEventCategory::Other
        );
    }

    #[test]
    fn public_role_sees_only_public_events() {
        let seat = SeatId::from_index(1);

        assert!(EventVisibility::Public.is_visible_to(ViewerRole::Public, None));
        assert!(EventVisibility::Public.is_visible_to(ViewerRole::Public, Some(seat)));
        assert!(!EventVisibility::Seat(seat).is_visible_to(ViewerRole::Public, Some(seat)));
        assert!(!EventVisibility::FullOnly.is_visible_to(ViewerRole::Public, Some(seat)));
    }

    #[test]
    fn seat_role_sees_public_and_own_seat_events_only() {
        let own_seat = SeatId::from_index(1);
        let other_seat = SeatId::from_index(2);

        assert!(EventVisibility::Public.is_visible_to(ViewerRole::Seat, Some(own_seat)));
        assert!(EventVisibility::Public.is_visible_to(ViewerRole::Seat, None));
        assert!(EventVisibility::Seat(own_seat).is_visible_to(ViewerRole::Seat, Some(own_seat),));
        assert!(!EventVisibility::Seat(own_seat).is_visible_to(ViewerRole::Seat, Some(other_seat),));
        assert!(!EventVisibility::Seat(own_seat).is_visible_to(ViewerRole::Seat, None));
        assert!(!EventVisibility::FullOnly.is_visible_to(ViewerRole::Seat, Some(own_seat)));
        assert!(!EventVisibility::FullOnly.is_visible_to(ViewerRole::Seat, None));
    }

    #[test]
    fn spectator_and_admin_see_every_visibility() {
        let seat = SeatId::from_index(1);

        for visibility in [
            EventVisibility::Public,
            EventVisibility::Seat(seat),
            EventVisibility::FullOnly,
        ] {
            assert!(visibility.is_visible_to(ViewerRole::Spectator, None));
            assert!(visibility.is_visible_to(ViewerRole::Spectator, Some(seat)));
            assert!(visibility.is_visible_to(ViewerRole::Admin, None));
            assert!(visibility.is_visible_to(ViewerRole::Admin, Some(seat)));
        }
    }

    #[test]
    fn public_and_seats_never_see_full_only_thoughts() {
        let seat = SeatId::from_index(1);
        let event = NewHistoryEvent::at_seat(Utc::now(), seat, thought_payload());

        assert!(!event.visibility.is_visible_to(ViewerRole::Public, None));
        assert!(event.visibility.is_visible_to(ViewerRole::Seat, Some(seat)));
        assert!(!event.visibility.is_visible_to(ViewerRole::Seat, Some(SeatId::from_index(2))));
        assert!(event.visibility.is_visible_to(ViewerRole::Spectator, None));
    }

    #[test]
    fn constructors_assign_expected_visibility_and_payload() {
        let now = Utc::now();

        let public = NewHistoryEvent::public(now, game_payload());
        assert_eq!(public.visibility, EventVisibility::Public);
        assert_eq!(public.occurred_at, now);

        let full_only = NewHistoryEvent::full_only(now, game_payload());
        assert_eq!(full_only.visibility, EventVisibility::FullOnly);
    }
}
