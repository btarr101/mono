use agent_knights_core::{EventVisibility, HistoryEventCategory, SeatId};
use ironsmith::{
    events::{EventKind, LifeGainEvent, LifeLossEvent, LifePaidEvent},
    game_state::GameState,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawGameEvent {
    pub turn: u32,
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

impl RawGameEvent {
    /// Default history visibility for an extracted event. Private draws are
    /// visible only to the acting seat (or full viewers when the actor is lost).
    pub fn default_visibility(&self) -> EventVisibility {
        match self.kind.as_str() {
            "Draw" | "CardsDrawn" => self.actor.map(EventVisibility::Seat).unwrap_or(EventVisibility::FullOnly),
            _ => EventVisibility::Public,
        }
    }
}

/// Stable public label for an extracted event kind, independent of Rust's
/// `Debug` representation.
pub fn event_kind_label(kind: EventKind) -> &'static str {
    match kind {
        EventKind::Damage => "Damage",
        EventKind::DamagePrevented => "DamagePrevented",
        EventKind::ZoneChange => "ZoneChange",
        EventKind::ObjectLeavesGame => "ObjectLeavesGame",
        EventKind::Draw => "Draw",
        EventKind::LifeGain => "LifeGain",
        EventKind::LifeLoss => "LifeLoss",
        EventKind::PlayerLosesGame => "PlayerLosesGame",
        EventKind::PutCounters => "PutCounters",
        EventKind::RemoveCounters => "RemoveCounters",
        EventKind::BecomeTapped => "BecomeTapped",
        EventKind::BecomeUntapped => "BecomeUntapped",
        EventKind::PermanentsUntapStep => "PermanentsUntapStep",
        EventKind::Destroy => "Destroy",
        EventKind::Sacrifice => "Sacrifice",
        EventKind::GiftGiven => "GiftGiven",
        EventKind::CreateTokens => "CreateTokens",
        EventKind::SearchLibrary => "SearchLibrary",
        EventKind::ShuffleLibrary => "ShuffleLibrary",
        EventKind::EnterBattlefield => "EnterBattlefield",
        EventKind::MoveCounters => "MoveCounters",
        EventKind::MarkersChanged => "MarkersChanged",
        EventKind::Discard => "Discard",
        EventKind::SpellCast => "SpellCast",
        EventKind::SpellCopied => "SpellCopied",
        EventKind::LandPlayed => "LandPlayed",
        EventKind::AbilityActivated => "AbilityActivated",
        EventKind::AbilityTriggered => "AbilityTriggered",
        EventKind::ManaAdded => "ManaAdded",
        EventKind::ManaSpent => "ManaSpent",
        EventKind::BecomesTargeted => "BecomesTargeted",
        EventKind::CreatureAttacked => "CreatureAttacked",
        EventKind::CreatureAttackedAndUnblocked => "CreatureAttackedAndUnblocked",
        EventKind::CreatureBlocked => "CreatureBlocked",
        EventKind::CreatureBecameBlocked => "CreatureBecameBlocked",
        EventKind::BeginningOfUpkeep => "BeginningOfUpkeep",
        EventKind::BeginningOfDrawStep => "BeginningOfDrawStep",
        EventKind::BeginningOfEndStep => "BeginningOfEndStep",
        EventKind::BeginningOfCleanupStep => "BeginningOfCleanupStep",
        EventKind::BeginningOfCombat => "BeginningOfCombat",
        EventKind::EndOfCombat => "EndOfCombat",
        EventKind::BeginningOfPrecombatMainPhase => "BeginningOfPrecombatMainPhase",
        EventKind::BeginningOfPostcombatMainPhase => "BeginningOfPostcombatMainPhase",
        EventKind::BecameMonstrous => "BecameMonstrous",
        EventKind::Mutated => "Mutated",
        EventKind::CardsDrawn => "CardsDrawn",
        EventKind::CardDiscarded => "CardDiscarded",
        EventKind::CounterPlaced => "CounterPlaced",
        EventKind::PermanentTapped => "PermanentTapped",
        EventKind::PermanentUntapped => "PermanentUntapped",
        EventKind::KeywordAction => "KeywordAction",
        EventKind::DieRolled => "DieRolled",
        EventKind::CoinFlipped => "CoinFlipped",
        EventKind::DayNightChanged => "DayNightChanged",
        EventKind::PlayersFinishedVoting => "PlayersFinishedVoting",
        EventKind::Transformed => "Transformed",
        EventKind::Converted => "Converted",
        EventKind::TurnedFaceUp => "TurnedFaceUp",
        EventKind::ControlChanged => "ControlChanged",
        EventKind::PermanentPhasedOut => "PermanentPhasedOut",
        EventKind::ObjectBecameUnattached => "ObjectBecameUnattached",
        EventKind::SpellCountered => "SpellCountered",
        EventKind::CardRevealed => "CardRevealed",
        EventKind::StateTrigger => "StateTrigger",
        EventKind::ChapterAbilityResolved => "ChapterAbilityResolved",
        EventKind::ObjectBecameAttached => "ObjectBecameAttached",
        EventKind::PermanentPhasedIn => "PermanentPhasedIn",
        EventKind::CardMilled => "CardMilled",
        EventKind::PlayerAttackDeclaration => "PlayerAttackDeclaration",
        EventKind::ManaLost => "ManaLost",
        EventKind::LifePaid => "LifePaid",
        EventKind::MonarchChanged => "MonarchChanged",
        EventKind::BeginningOfDeclareAttackersStep => "BeginningOfDeclareAttackersStep",
        EventKind::StackObjectAdded => "StackObjectAdded",
        EventKind::DungeonRoomEntered => "DungeonRoomEntered",
        EventKind::CharacteristicGained => "CharacteristicGained",
        EventKind::SpellResolved => "SpellResolved",
    }
}

/// Broad display category for an engine event, kept exhaustive over
/// `EventKind` so new engine events must choose a bucket at compile time.
pub fn event_kind_category(kind: EventKind) -> HistoryEventCategory {
    use HistoryEventCategory::*;
    match kind {
        EventKind::SpellCast | EventKind::SpellResolved | EventKind::SpellCountered | EventKind::SpellCopied => Spell,
        EventKind::AbilityActivated | EventKind::AbilityTriggered => Ability,
        EventKind::LandPlayed => Land,
        EventKind::CreatureAttacked
        | EventKind::CreatureAttackedAndUnblocked
        | EventKind::CreatureBlocked
        | EventKind::CreatureBecameBlocked
        | EventKind::PlayerAttackDeclaration => Combat,
        EventKind::Damage | EventKind::DamagePrevented => Damage,
        EventKind::LifeGain | EventKind::LifeLoss | EventKind::LifePaid | EventKind::PlayerLosesGame => Life,
        EventKind::EnterBattlefield
        | EventKind::ObjectLeavesGame
        | EventKind::Destroy
        | EventKind::Sacrifice
        | EventKind::ControlChanged
        | EventKind::TurnedFaceUp
        | EventKind::Transformed
        | EventKind::Converted
        | EventKind::BecameMonstrous
        | EventKind::Mutated
        | EventKind::CreateTokens => Permanent,
        EventKind::Draw
        | EventKind::CardsDrawn
        | EventKind::Discard
        | EventKind::CardDiscarded
        | EventKind::CardMilled
        | EventKind::CardRevealed
        | EventKind::SearchLibrary => Card,
        EventKind::PutCounters | EventKind::RemoveCounters | EventKind::MoveCounters | EventKind::CounterPlaced => Counter,
        EventKind::BecomesTargeted => Target,
        EventKind::BecomeTapped
        | EventKind::BecomeUntapped
        | EventKind::PermanentsUntapStep
        | EventKind::PermanentTapped
        | EventKind::PermanentUntapped
        | EventKind::ManaAdded
        | EventKind::ManaSpent
        | EventKind::ManaLost => Resource,
        EventKind::BeginningOfUpkeep
        | EventKind::BeginningOfDrawStep
        | EventKind::BeginningOfEndStep
        | EventKind::BeginningOfCleanupStep
        | EventKind::BeginningOfCombat
        | EventKind::EndOfCombat
        | EventKind::BeginningOfPrecombatMainPhase
        | EventKind::BeginningOfPostcombatMainPhase
        | EventKind::BeginningOfDeclareAttackersStep => Phase,
        EventKind::ZoneChange
        | EventKind::ShuffleLibrary
        | EventKind::MarkersChanged
        | EventKind::KeywordAction
        | EventKind::StateTrigger
        | EventKind::CharacteristicGained
        | EventKind::ObjectBecameAttached
        | EventKind::ObjectBecameUnattached
        | EventKind::PermanentPhasedOut
        | EventKind::PermanentPhasedIn
        | EventKind::StackObjectAdded => Engine,
        EventKind::GiftGiven
        | EventKind::DieRolled
        | EventKind::CoinFlipped
        | EventKind::DayNightChanged
        | EventKind::PlayersFinishedVoting
        | EventKind::ChapterAbilityResolved
        | EventKind::MonarchChanged
        | EventKind::DungeonRoomEntered => Other,
    }
}

struct ExtractedEvent {
    event: RawGameEvent,
    life_seat: Option<usize>,
    actual_life_delta: Option<i32>,
}

/// Extract only event records that appeared since the last call.
///
/// Tracking a cursor avoids repeatedly cloning the whole turn history and
/// emitting duplicate history entries every turn.
pub fn extract_new_events(game: &GameState, cursor: &mut usize, turn: u32) -> Vec<RawGameEvent> {
    let records = &game.turn_store.turn_history.event_records;
    if records.len() < *cursor {
        *cursor = 0;
    }

    let mut extracted: Vec<ExtractedEvent> = records
        .iter()
        .skip(*cursor)
        .map(|record| {
            let event = &record.event;
            let object = record
                .object_snapshot
                .as_ref()
                .map(|snapshot| snapshot.name.clone())
                .or_else(|| event.snapshot().map(|snapshot| snapshot.name.clone()));
            let source = record.source_snapshot.as_ref().map(|snapshot| snapshot.name.clone());
            let actor = event
                .player()
                .or_else(|| record.object_snapshot.as_ref().map(|snapshot| snapshot.controller))
                .or_else(|| record.source_snapshot.as_ref().map(|snapshot| snapshot.controller))
                .map(|player| SeatId::from_index(player.index()));
            let kind = event_kind_label(event.kind()).to_owned();
            let category = event_kind_category(event.kind());
            let mut summary = kind.clone();
            if let Some(object) = &object {
                summary.push_str(": ");
                summary.push_str(object);
            }
            if let Some(source) = &source {
                summary.push_str(" (");
                summary.push_str(source);
                summary.push(')');
            }

            let mut amount = None;
            let mut life_seat = None;
            let mut actual_life_delta = None;
            if let Some(loss) = event.downcast::<LifeLossEvent>() {
                let delta = i32::try_from(loss.amount).unwrap_or(i32::MAX);
                amount = Some(loss.amount);
                life_seat = Some(loss.player.index());
                actual_life_delta = Some(-delta);
            } else if let Some(gain) = event.downcast::<LifeGainEvent>() {
                let delta = i32::try_from(gain.amount).unwrap_or(i32::MAX);
                amount = Some(gain.amount);
                life_seat = Some(gain.player.index());
                actual_life_delta = Some(delta);
            } else if let Some(paid) = event.downcast::<LifePaidEvent>() {
                let delta = i32::try_from(paid.amount).unwrap_or(i32::MAX);
                amount = Some(paid.amount);
                life_seat = Some(paid.player.index());
                actual_life_delta = Some(-delta);
            } else if let Some(damage) = event.downcast::<ironsmith::events::DamageEvent>() {
                // Player damage emits a follow-up LifeLossEvent; letting that
                // event own the life change keeps the reconstruction exact.
                amount = Some(damage.amount);
            }

            ExtractedEvent {
                event: RawGameEvent {
                    turn,
                    kind,
                    category,
                    actor,
                    object,
                    source,
                    summary,
                    amount,
                    life: None,
                },
                life_seat,
                actual_life_delta,
            }
        })
        .collect();

    // The engine only keeps the current life totals, so walk life-changing
    // events backwards from the observed total to recover each resulting life.
    let mut lives: Vec<i32> = game.players.iter().map(|player| player.life).collect();
    for extracted in extracted.iter_mut().rev() {
        let Some(seat) = extracted.life_seat else {
            continue;
        };
        let Some(life) = lives.get_mut(seat) else {
            continue;
        };
        let Some(delta) = extracted.actual_life_delta else {
            continue;
        };
        extracted.event.life = Some(*life);
        *life = life.saturating_sub(delta);
    }

    *cursor = records.len();
    extracted.into_iter().map(|extracted| extracted.event).collect()
}

#[cfg(test)]
mod tests {
    use ironsmith::{
        ObjectId, PlayerId, ProvNodeId,
        events::{DamageEvent, DamageTarget, EventCause},
        game_state::GameState,
        triggers::TriggerEvent,
    };

    use super::*;

    #[test]
    fn event_categories_map_representative_kinds() {
        assert_eq!(event_kind_category(EventKind::SpellCast), HistoryEventCategory::Spell);
        assert_eq!(event_kind_category(EventKind::Draw), HistoryEventCategory::Card);
        assert_eq!(event_kind_category(EventKind::ManaAdded), HistoryEventCategory::Resource);
        assert_eq!(event_kind_category(EventKind::BeginningOfCombat), HistoryEventCategory::Phase);
        assert_eq!(event_kind_category(EventKind::StackObjectAdded), HistoryEventCategory::Engine);
    }

    #[test]
    fn life_events_capture_amount_and_resulting_life() {
        let mut game = GameState::new(vec!["Alice".to_owned(), "Bob".to_owned()], 40);
        let alice = PlayerId::from_index(0);
        game.lose_life(alice, 3);
        game.gain_life(alice, 5);
        let loss = TriggerEvent::new_with_provenance(LifeLossEvent::from_effect(alice, 3), ProvNodeId::default());
        let gain = TriggerEvent::new_with_provenance(LifeGainEvent::new(alice, 5), ProvNodeId::default());
        game.turn_store.turn_history.record_event(&loss, None, None);
        game.turn_store.turn_history.record_event(&gain, None, None);

        let mut cursor = 0;
        let events = extract_new_events(&game, &mut cursor, 4);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, "LifeLoss");
        assert_eq!(events[0].amount, Some(3));
        assert_eq!(events[0].life, Some(37));
        assert_eq!(events[1].kind, "LifeGain");
        assert_eq!(events[1].amount, Some(5));
        assert_eq!(events[1].life, Some(42));
    }

    #[test]
    fn event_labels_and_default_visibility_are_stable() {
        use agent_knights_core::EventVisibility;
        assert_eq!(event_kind_label(EventKind::LifeLoss), "LifeLoss");
        assert_eq!(event_kind_label(EventKind::CardsDrawn), "CardsDrawn");
        let draw = RawGameEvent {
            turn: 1,
            kind: event_kind_label(EventKind::Draw).to_owned(),
            category: event_kind_category(EventKind::Draw),
            actor: Some(SeatId::from_index(1)),
            object: None,
            source: None,
            summary: "Draw".to_owned(),
            amount: None,
            life: None,
        };
        assert_eq!(draw.default_visibility(), EventVisibility::Seat(SeatId::from_index(1)));
        let public = RawGameEvent {
            kind: event_kind_label(EventKind::LifeLoss).to_owned(),
            ..draw.clone()
        };
        assert_eq!(public.default_visibility(), EventVisibility::Public);
        let anonymous_draw = RawGameEvent { actor: None, ..draw };
        assert_eq!(anonymous_draw.default_visibility(), EventVisibility::FullOnly);
    }

    #[test]
    fn player_damage_does_not_double_count_life_loss() {
        let mut game = GameState::new(vec!["Alice".to_owned(), "Bob".to_owned()], 40);
        let bob = PlayerId::from_index(1);
        game.lose_life(bob, 4);
        let damage = DamageEvent::with_cause(
            ObjectId::from_raw(1),
            DamageTarget::Player(bob),
            4,
            true,
            EventCause::combat_damage(ObjectId::from_raw(1)),
        );
        let loss = LifeLossEvent::new(bob, 4, true);
        let damage = TriggerEvent::new_with_provenance(damage, ProvNodeId::default());
        let loss = TriggerEvent::new_with_provenance(loss, ProvNodeId::default());
        game.turn_store.turn_history.record_event(&damage, None, None);
        game.turn_store.turn_history.record_event(&loss, None, None);

        let mut cursor = 0;
        let events = extract_new_events(&game, &mut cursor, 4);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, "Damage");
        assert_eq!(events[0].amount, Some(4));
        assert_eq!(events[0].life, None);
        assert_eq!(events[1].kind, "LifeLoss");
        assert_eq!(events[1].amount, Some(4));
        assert_eq!(events[1].life, Some(36));
    }
}
