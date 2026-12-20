use std::collections::BTreeMap;

use agent_knights_core::{
    turn_position, AttachmentTargetView, CommanderDamageView, GameObjectId, GameObjectView, PublicPlayerState, SeatId, ZoneKind,
};
use ironsmith::{
    game_state::{GameState, Target},
    mana::ManaSymbol,
    object::AttachmentTarget,
    runtime_display,
    snapshot::ObjectSnapshot,
    triggers::{compute_trigger_identity, TriggerIdentity},
    zone::Zone,
    Ability, AbilityKind, ObjectId, PlayerId, StackEntry,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineSnapshot {
    pub round: u32,
    pub turn: u32,
    pub phase: String,
    pub step: Option<String>,
    pub active_seat: Option<SeatId>,
    pub priority_seat: Option<SeatId>,
    pub players: Vec<EnginePlayer>,
    pub battlefield: Vec<GameObjectView>,
    pub stack: Vec<EngineStackObject>,
    pub combat: Option<EngineCombat>,
}

impl Default for EngineSnapshot {
    fn default() -> Self {
        Self {
            round: 0,
            turn: 0,
            phase: String::new(),
            step: None,
            active_seat: None,
            priority_seat: None,
            players: Vec::new(),
            battlefield: Vec::new(),
            stack: Vec::new(),
            combat: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnginePlayer {
    pub public: PublicPlayerState,
    pub hand: Vec<GameObjectView>,
    pub library: Vec<GameObjectView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineStackObject {
    pub object_id: GameObjectId,
    pub name: String,
    pub ability_text: Option<String>,
    pub controller: SeatId,
    pub face_down: bool,
    pub is_ability: bool,
    pub targets: Vec<EngineTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineTarget {
    Player { seat: SeatId, name: String },
    Object { object_id: GameObjectId, name: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineCombat {
    pub attacking_seat: Option<SeatId>,
    pub attackers: Vec<EngineAttacker>,
    pub blockers: Vec<EngineBlocker>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineAttacker {
    pub creature: GameObjectId,
    pub target: EngineAttackTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineAttackTarget {
    Player { seat: SeatId, name: String },
    Planeswalker { object_id: GameObjectId, name: String },
    Battle { object_id: GameObjectId, name: String },
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineBlocker {
    pub blocker: GameObjectId,
    pub attacker: GameObjectId,
}

pub fn snapshot(game: &GameState) -> EngineSnapshot {
    let players = game
        .players
        .iter()
        .map(|player| EnginePlayer {
            public: public_player_state(game, player),
            hand: player.hand.iter().copied().map(|id| object_view(game, id)).collect(),
            library: player.library.iter().copied().map(|id| object_view(game, id)).collect(),
        })
        .collect();

    let battlefield = game.battlefield.iter().copied().map(|id| object_view(game, id)).collect();

    let stack = game
        .stack
        .iter()
        .map(|entry| {
            let face_down = !entry.is_ability && game.is_face_down(entry.object_id);
            let name = if entry.is_ability {
                entry
                    .source_name
                    .clone()
                    .or_else(|| object_name(game, entry.object_id))
                    .unwrap_or_else(|| "ability".to_owned())
            } else {
                object_name(game, entry.object_id).unwrap_or_else(|| format!("object {}", entry.object_id.0))
            };
            EngineStackObject {
                object_id: GameObjectId::from_raw(entry.object_id.0),
                name,
                ability_text: stack_ability_text(game, entry),
                controller: SeatId::from_index(entry.controller.index()),
                face_down,
                is_ability: entry.is_ability,
                targets: entry.targets.iter().map(|target| engine_target(game, *target)).collect(),
            }
        })
        .collect();

    let combat = combat_snapshot(game);

    let position = turn_position(game.turn.turn_number, game.players.len());
    EngineSnapshot {
        round: position.round,
        turn: position.turn,
        phase: game.turn.phase.name().to_owned(),
        step: game.turn.step.map(|step| step.name().to_owned()),
        active_seat: Some(SeatId::from_index(game.turn.active_player.index())),
        priority_seat: game.turn.priority_player.map(PlayerId::index).map(SeatId::from_index),
        players,
        battlefield,
        stack,
        combat,
    }
}

fn stack_ability_text(game: &GameState, entry: &StackEntry) -> Option<String> {
    if !entry.is_ability {
        return None;
    }
    let snapshot = entry.source_snapshot.as_ref();
    let index = if let Some(index) = entry.ability_index {
        Some(index)
    } else {
        entry
            .trigger_identity
            .and_then(|identity| trigger_ability_index(snapshot, game, entry.object_id, identity))
    };

    index
        .and_then(|index| {
            snapshot
                .and_then(|snapshot| snapshot_ability_text(snapshot, index))
                .or_else(|| object_ability_text(game, entry.object_id, index))
        })
        .or_else(|| {
            let effects = entry.ability_effects.as_deref()?;
            runtime_display::effect_sentences::effect_summary_text(game, entry.object_id, snapshot, entry.ability_index, effects)
        })
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn trigger_ability_index(
    snapshot: Option<&ObjectSnapshot>,
    game: &GameState,
    object_id: ObjectId,
    identity: TriggerIdentity,
) -> Option<usize> {
    snapshot
        .and_then(|snapshot| {
            snapshot
                .abilities
                .iter()
                .position(|ability| triggered_identity(ability) == Some(identity))
        })
        .or_else(|| {
            game.object(object_id).and_then(|object| {
                object
                    .abilities
                    .iter()
                    .position(|ability| triggered_identity(ability) == Some(identity))
            })
        })
}

fn triggered_identity(ability: &Ability) -> Option<TriggerIdentity> {
    match &ability.kind {
        AbilityKind::Static(_) | AbilityKind::Activated(_) => None,
        AbilityKind::Triggered(triggered) => Some(compute_trigger_identity(triggered)),
    }
}

fn snapshot_ability_text(snapshot: &ObjectSnapshot, index: usize) -> Option<String> {
    let ability = snapshot.abilities.get(index)?;
    Some(
        runtime_display::aligned_ability_label(
            &snapshot.ability_labels,
            &snapshot.compiled_card_text,
            snapshot.abilities.len(),
            index,
        )
        .unwrap_or_else(|| runtime_display::ability_surface_text(ability)),
    )
}

fn object_ability_text(game: &GameState, object_id: ObjectId, index: usize) -> Option<String> {
    runtime_display::printed_ability_line_for_object(game, object_id, index).or_else(|| {
        game.current_characteristics(object_id).and_then(|characteristics| {
            characteristics
                .abilities
                .get(index)
                .map(runtime_display::ability_surface_text)
        })
    })
}

fn public_player_state(game: &GameState, player: &ironsmith::player::Player) -> PublicPlayerState {
    let seat = SeatId::from_index(player.id.index());
    let graveyard = player.graveyard.iter().copied().map(|id| object_view(game, id)).collect();
    let exile = game
        .exile
        .iter()
        .copied()
        .filter(|id| game.object(*id).is_some_and(|object| object.owner == player.id))
        .map(|id| object_view(game, id))
        .collect();
    let command_zone = game
        .command_zone
        .iter()
        .copied()
        .filter(|id| game.object(*id).is_some_and(|object| object.owner == player.id))
        .map(|id| object_view(game, id))
        .collect();
    let commander_damage = player
        .commander_damage
        .iter()
        .filter_map(|(commander, damage)| {
            game.object(*commander).map(|object| CommanderDamageView {
                from_seat: SeatId::from_index(object.owner.index()),
                damage: *damage,
            })
        })
        .collect();

    PublicPlayerState {
        seat,
        player_name: player.name.clone(),
        eliminated: player.has_lost || player.has_left_game,
        life: player.life,
        hand_size: player.hand.len(),
        library_size: player.library.len(),
        graveyard,
        exile,
        command_zone,
        poison_counters: player.poison_counters,
        commander_damage,
    }
}

fn object_view(game: &GameState, id: ObjectId) -> GameObjectView {
    let object_id = GameObjectId::from_raw(id.0);
    let Some(object) = game.object(id) else {
        return GameObjectView {
            object_id,
            name: format!("object {}", id.0),
            zone: ZoneKind::Battlefield,
            owner: SeatId::from_index(0),
            controller: SeatId::from_index(0),
            tapped: false,
            face_down: false,
            is_commander: false,
            mana_cost: None,
            type_line: String::new(),
            power: None,
            toughness: None,
            counters: BTreeMap::new(),
            attached_to: None,
            attachments: Vec::new(),
            buffs: Vec::new(),
            command_tax: 0,
        };
    };

    let controller = game.controller_of(object);
    let counters: BTreeMap<String, u32> = object
        .counters
        .counts()
        .iter()
        .map(|(counter, count)| (counter.description().into_owned(), *count))
        .collect();
    let characteristics = if object.zone == Zone::Battlefield {
        game.current_characteristics_shared(id)
    } else {
        None
    };
    let (power, toughness) = characteristics
        .as_ref()
        .map_or((None, None), |chars| (chars.power, chars.toughness));
    let (attached_to, attachments, buffs) = if object.zone == Zone::Battlefield {
        let attached_to = object.attached_to.map(|target| match target {
            AttachmentTarget::Object(target) => AttachmentTargetView::Object {
                object_id: GameObjectId::from_raw(target.0),
            },
            AttachmentTarget::Player(player) => AttachmentTargetView::Player {
                seat: SeatId::from_index(player.index()),
            },
        });
        let attachments = object
            .attachments
            .iter()
            .map(|attached| GameObjectId::from_raw(attached.0))
            .collect();
        let buffs = object_buffs(object, characteristics.as_deref());
        (attached_to, attachments, buffs)
    } else {
        (None, Vec::new(), Vec::new())
    };
    let command_tax = if object.zone == Zone::Command && game.is_commander(id) {
        game.commander_cast_count(id).saturating_mul(2)
    } else {
        0
    };

    GameObjectView {
        object_id,
        name: object.name.to_string(),
        zone: zone_kind(object.zone),
        owner: SeatId::from_index(object.owner.index()),
        controller: SeatId::from_index(controller.index()),
        tapped: game.is_tapped(id),
        face_down: game.is_face_down(id),
        is_commander: game.is_commander(id),
        mana_cost: object.mana_cost.as_ref().map(|cost| format_mana_pips(cost.pips())),
        type_line: type_line(object),
        power,
        toughness,
        counters,
        attached_to,
        attachments,
        buffs,
        command_tax,
    }
}

fn object_buffs(
    object: &ironsmith::object::Object,
    characteristics: Option<&ironsmith::continuous::CalculatedCharacteristics>,
) -> Vec<String> {
    let Some(characteristics) = characteristics else {
        return Vec::new();
    };
    let mut buffs = Vec::new();
    if let (Some(power), Some(toughness), Some(base_power), Some(base_toughness)) = (
        characteristics.power,
        characteristics.toughness,
        characteristics.base_power,
        characteristics.base_toughness,
    ) {
        let (counter_power, counter_toughness) = object.pt_counter_deltas();
        let power_delta = i128::from(power) - i128::from(base_power) - counter_power;
        let toughness_delta = i128::from(toughness) - i128::from(base_toughness) - counter_toughness;
        if power_delta != 0 || toughness_delta != 0 {
            buffs.push(format!("{power_delta:+}/{toughness_delta:+}"));
        }
    }
    for label in characteristics.ability_labels.iter() {
        if object.ability_labels.iter().any(|printed| printed == label) {
            continue;
        }
        let text = label.lines().next().unwrap_or(label).trim();
        if !text.is_empty() && text.len() <= 80 && !buffs.iter().any(|buff| buff == text) {
            buffs.push(text.to_owned());
        }
    }
    buffs
}

fn zone_kind(zone: Zone) -> ZoneKind {
    match zone {
        Zone::Battlefield => ZoneKind::Battlefield,
        Zone::Stack => ZoneKind::Stack,
        Zone::Graveyard => ZoneKind::Graveyard,
        Zone::Exile => ZoneKind::Exile,
        Zone::Command => ZoneKind::Command,
        Zone::Hand => ZoneKind::Hand,
        Zone::Library => ZoneKind::Library,
        Zone::Ante | Zone::OutsideGame => ZoneKind::Exile,
    }
}

fn type_line(object: &ironsmith::object::Object) -> String {
    let mut parts = Vec::new();
    parts.extend(object.supertypes.iter().map(|value| value.name().to_string()));
    parts.extend(object.card_types.iter().map(|value| value.name().to_string()));
    let mut line = parts.join(" ");
    if !object.subtypes.is_empty() {
        let subtypes = object
            .subtypes
            .iter()
            .map(|value| value.display_name())
            .collect::<Vec<_>>()
            .join(" ");
        line = format!("{line} — {subtypes}");
    }
    line
}

fn format_mana_pips(pips: &[Vec<ManaSymbol>]) -> String {
    let mut parts = Vec::new();
    for pip in pips {
        if pip.len() == 1 {
            parts.push(format_symbol(&pip[0]));
        } else {
            let alts = pip.iter().map(format_symbol).collect::<Vec<_>>().join("/");
            parts.push(format!("({alts})"));
        }
    }
    if parts.is_empty() {
        "0".to_owned()
    } else {
        parts.join("")
    }
}

fn format_symbol(symbol: &ManaSymbol) -> String {
    match symbol {
        ManaSymbol::White => "W".to_owned(),
        ManaSymbol::Blue => "U".to_owned(),
        ManaSymbol::Black => "B".to_owned(),
        ManaSymbol::Red => "R".to_owned(),
        ManaSymbol::Green => "G".to_owned(),
        ManaSymbol::Colorless => "C".to_owned(),
        ManaSymbol::Generic(n) => n.to_string(),
        ManaSymbol::Snow => "S".to_owned(),
        ManaSymbol::Life(n) => format!("P{n}"),
        ManaSymbol::X => "X".to_owned(),
    }
}

fn player_name(game: &GameState, player: PlayerId) -> String {
    game.player(player)
        .map(|player| player.name.clone())
        .unwrap_or_else(|| format!("Seat {}", player.index() + 1))
}

fn object_name(game: &GameState, id: ObjectId) -> Option<String> { game.object(id).map(|object| object.name.to_string()) }

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(name: &str, text: &str) -> ironsmith::CardDefinition {
        ironsmith_registry::compile_to_runtime_definition(name, text.to_owned(), false).expect("compile test card")
    }

    fn creature(game: &mut GameState, name: &str, owner: PlayerId, zone: Zone) -> ObjectId {
        let definition = definition(name, "Type: Creature\nPower/Toughness: 2/2");
        game.create_object_from_definition(&definition, owner, zone)
    }

    #[test]
    fn snapshot_exposes_attachments_and_commander_tax() {
        let mut game = GameState::new(vec!["Alice".to_owned(), "Bob".to_owned()], 40);
        let alice = PlayerId(0);

        let commander = creature(&mut game, "Commander", alice, Zone::Command);
        game.set_as_commander(commander, alice);
        game.record_commander_cast_from_command_zone(commander);

        let host = creature(&mut game, "Host", alice, Zone::Battlefield);
        game.create_object_from_definition(
            &definition("Anthem", "Type: Enchantment\nCreatures you control get +1/+1."),
            alice,
            Zone::Battlefield,
        );
        game.refresh_continuous_state().expect("refresh continuous state");
        let equipment = game.create_object_from_definition(&definition("Equipment", "Type: Artifact"), alice, Zone::Battlefield);
        let aura = game.create_object_from_definition(&definition("Player Aura", "Type: Enchantment"), alice, Zone::Battlefield);
        game.object_mut(equipment).unwrap().attached_to = Some(AttachmentTarget::Object(host));
        game.object_mut(host).unwrap().attachments.push(equipment);
        game.object_mut(aura).unwrap().attached_to = Some(AttachmentTarget::Player(alice));

        let snapshot = snapshot(&game);
        let commander_view = snapshot.players[0]
            .public
            .command_zone
            .iter()
            .find(|object| object.object_id == GameObjectId::from_raw(commander.0))
            .expect("commander in command zone");
        assert_eq!(commander_view.command_tax, 2);

        let host_view = snapshot
            .battlefield
            .iter()
            .find(|object| object.object_id == GameObjectId::from_raw(host.0))
            .expect("host on battlefield");
        assert_eq!(host_view.attachments, vec![GameObjectId::from_raw(equipment.0)]);
        assert_eq!((host_view.power, host_view.toughness), (Some(3), Some(3)));
        assert_eq!(host_view.buffs, vec!["+1/+1".to_owned()]);

        let equipment_view = snapshot
            .battlefield
            .iter()
            .find(|object| object.object_id == GameObjectId::from_raw(equipment.0))
            .expect("equipment on battlefield");
        assert_eq!(
            equipment_view.attached_to,
            Some(AttachmentTargetView::Object {
                object_id: GameObjectId::from_raw(host.0),
            })
        );

        let aura_view = snapshot
            .battlefield
            .iter()
            .find(|object| object.object_id == GameObjectId::from_raw(aura.0))
            .expect("aura on battlefield");
        assert_eq!(
            aura_view.attached_to,
            Some(AttachmentTargetView::Player {
                seat: SeatId::from_index(0)
            })
        );
    }

    #[test]
    fn snapshot_marks_eliminated_players() {
        let mut game = GameState::new(vec!["Alice".to_owned(), "Bob".to_owned()], 40);
        game.mark_player_lost(PlayerId(1)).expect("mark Bob lost");

        let snapshot = snapshot(&game);
        assert!(!snapshot.players[0].public.eliminated);
        assert!(snapshot.players[1].public.eliminated);
    }

    #[test]
    fn snapshot_reports_ability_text_for_stack_abilities() {
        let mut game = GameState::new(vec!["Alice".to_owned(), "Bob".to_owned()], 40);
        let alice = PlayerId(0);
        let source = game.create_object_from_definition(
            &definition("Tap Creature", "Type: Creature\nPower/Toughness: 1/1\n{T}: You gain 1 life."),
            alice,
            Zone::Battlefield,
        );
        game.refresh_continuous_state().expect("refresh continuous state");
        let source_snapshot = ObjectSnapshot::try_from_object_id(&game, source)
            .expect("snapshot source")
            .expect("source exists");
        game.stack.push(
            StackEntry::ability(source, alice, Vec::new())
                .with_ability_index(0)
                .with_source_info(source_snapshot.stable_id, source_snapshot.name.clone())
                .with_source_snapshot(source_snapshot),
        );

        let snapshot = snapshot(&game);
        let ability = snapshot.stack.first().expect("ability on stack");
        let text = ability.ability_text.as_deref().expect("ability text");
        assert!(ability.is_ability);
        assert!(text.contains("You gain 1 life"), "unexpected ability text: {text}");
    }
}

fn engine_target(game: &GameState, target: Target) -> EngineTarget {
    match target {
        Target::Player(player) => EngineTarget::Player {
            seat: SeatId::from_index(player.index()),
            name: player_name(game, player),
        },
        Target::Object(id) => EngineTarget::Object {
            object_id: GameObjectId::from_raw(id.0),
            name: object_name(game, id).unwrap_or_else(|| format!("object {}", id.0)),
        },
    }
}

fn combat_snapshot(game: &GameState) -> Option<EngineCombat> {
    let combat = game.combat.as_ref()?;
    if combat.attackers.is_empty() && combat.blockers.is_empty() {
        return None;
    }

    let attackers = combat
        .attackers
        .iter()
        .map(|attacker| EngineAttacker {
            creature: GameObjectId::from_raw(attacker.creature.0),
            target: engine_attack_target(game, &attacker.target),
        })
        .collect();
    let blockers = combat
        .blockers
        .iter()
        .flat_map(|(attacker, blockers)| {
            blockers.iter().map(move |blocker| EngineBlocker {
                blocker: GameObjectId::from_raw(blocker.0),
                attacker: GameObjectId::from_raw(attacker.0),
            })
        })
        .collect();
    let attacking_seat = if combat.attackers.is_empty() {
        None
    } else {
        Some(SeatId::from_index(game.turn.active_player.index()))
    };

    Some(EngineCombat {
        attacking_seat,
        attackers,
        blockers,
    })
}

fn engine_attack_target(game: &GameState, target: &ironsmith::combat_state::AttackTarget) -> EngineAttackTarget {
    match target {
        ironsmith::combat_state::AttackTarget::Player(player) => EngineAttackTarget::Player {
            seat: SeatId::from_index(player.index()),
            name: player_name(game, *player),
        },
        ironsmith::combat_state::AttackTarget::Planeswalker(id) => EngineAttackTarget::Planeswalker {
            object_id: GameObjectId::from_raw(id.0),
            name: object_name(game, *id).unwrap_or_else(|| "planeswalker".to_owned()),
        },
        ironsmith::combat_state::AttackTarget::Battle(id) => EngineAttackTarget::Battle {
            object_id: GameObjectId::from_raw(id.0),
            name: object_name(game, *id).unwrap_or_else(|| "battle".to_owned()),
        },
        ironsmith::combat_state::AttackTarget::Nothing { .. } => EngineAttackTarget::None,
    }
}
