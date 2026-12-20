use std::collections::BTreeMap;

use agent_knights_core::{CommanderDamageView, GameObjectId, GameObjectView, PublicPlayerState, SeatId, ZoneKind, turn_position};
use ironsmith::{
    ObjectId, PlayerId,
    game_state::{GameState, Target},
    mana::ManaSymbol,
    zone::Zone,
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
        };
    };

    let controller = game.controller_of(object);
    let counters = object
        .counters
        .counts()
        .iter()
        .map(|(counter, count)| (counter.description().into_owned(), *count))
        .collect();
    let (power, toughness) = if object.zone == Zone::Battlefield {
        (game.current_power(id), game.current_toughness(id))
    } else {
        (None, None)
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
    }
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
    if parts.is_empty() { "0".to_owned() } else { parts.join("") }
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
