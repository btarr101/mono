use std::collections::BTreeMap;

use ironsmith::{
    ObjectId, PlayerId,
    game_state::{GameState, Target},
    mana::ManaSymbol,
    zone::Zone,
};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct TargetView {
    pub kind: String,
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AttackTargetView {
    pub kind: String,
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SeatGameView {
    pub seat: usize,
    pub turn: u32,
    pub active_player: usize,
    pub priority_player: Option<usize>,
    pub phase: String,
    pub step: Option<String>,
    pub players: Vec<PlayerView>,
    pub stack: Vec<StackEntryView>,
    pub battlefield: Vec<ObjectView>,
    pub exile: Vec<ObjectView>,
    pub your_hand: Vec<ObjectView>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlayerView {
    pub seat: usize,
    pub name: String,
    pub life: i32,
    pub mana_pool: ManaPoolView,
    pub hand_count: usize,
    pub library_count: usize,
    pub graveyard: Vec<ObjectView>,
    pub command_zone: Vec<ObjectView>,
    pub commander_damage: BTreeMap<String, u32>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ManaPoolView {
    pub white: u64,
    pub blue: u64,
    pub black: u64,
    pub red: u64,
    pub green: u64,
    pub colorless: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ObjectView {
    pub id: u64,
    pub name: String,
    pub zone: String,
    pub owner: usize,
    pub controller: usize,
    pub tapped: bool,
    pub is_commander: bool,
    pub mana_cost: Option<String>,
    pub type_line: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toughness: Option<i32>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub counters: BTreeMap<String, u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StackEntryView {
    pub object_id: u64,
    pub name: String,
    pub controller: usize,
    pub is_ability: bool,
    pub targets: Vec<TargetView>,
}

pub fn player_name(game: &GameState, player: PlayerId) -> String {
    game.player(player)
        .map(|player| player.name.clone())
        .unwrap_or_else(|| format!("Seat {}", player.index() + 1))
}

pub fn target_view(game: &GameState, target: Target) -> TargetView {
    match target {
        Target::Player(player) => TargetView {
            kind: "player".to_string(),
            id: player.index() as u64,
            name: player_name(game, player),
        },
        Target::Object(id) => TargetView {
            kind: "object".to_string(),
            id: id.0,
            name: game
                .object(id)
                .map(|object| object.name.to_string())
                .unwrap_or_else(|| format!("object {}", id.0)),
        },
    }
}

pub fn build_seat_game_view(game: &GameState, viewer: PlayerId) -> SeatGameView {
    let players = game
        .players
        .iter()
        .map(|player| build_player_view(game, viewer, player))
        .collect();

    let stack = game
        .stack
        .iter()
        .map(|entry| {
            let hidden = !entry.is_ability
                && game.is_face_down(entry.object_id)
                && game
                    .controller_of_id(entry.object_id)
                    .is_some_and(|controller| controller != viewer);
            let name = if hidden {
                "Face-down spell".to_string()
            } else if entry.is_ability {
                entry
                    .source_name
                    .clone()
                    .or_else(|| game.object(entry.object_id).map(|object| object.name.to_string()))
                    .unwrap_or_else(|| "ability".to_string())
            } else {
                game.object(entry.object_id)
                    .map(|object| object.name.to_string())
                    .unwrap_or_else(|| format!("object {}", entry.object_id.0))
            };
            StackEntryView {
                object_id: entry.object_id.0,
                name,
                controller: entry.controller.index(),
                is_ability: entry.is_ability,
                targets: entry.targets.iter().map(|target| target_view(game, *target)).collect(),
            }
        })
        .collect();

    let battlefield = game
        .battlefield
        .iter()
        .copied()
        .map(|id| object_view(game, viewer, id))
        .collect();
    let exile = game.exile.iter().copied().map(|id| object_view(game, viewer, id)).collect();
    let your_hand = game
        .player(viewer)
        .map(|player| player.hand.iter().copied().map(|id| object_view(game, viewer, id)).collect())
        .unwrap_or_default();

    SeatGameView {
        seat: viewer.index(),
        turn: game.turn.turn_number,
        active_player: game.turn.active_player.index(),
        priority_player: game.turn.priority_player.map(PlayerId::index),
        phase: game.turn.phase.name().to_string(),
        step: game.turn.step.map(|step| step.name().to_string()),
        players,
        stack,
        battlefield,
        exile,
        your_hand,
    }
}

fn build_player_view(game: &GameState, viewer: PlayerId, player: &ironsmith::player::Player) -> PlayerView {
    let graveyard = player
        .graveyard
        .iter()
        .copied()
        .map(|id| object_view(game, viewer, id))
        .collect();
    let command_zone = game
        .command_zone
        .iter()
        .copied()
        .filter(|id| game.object(*id).is_some_and(|object| object.owner == player.id))
        .map(|id| object_view(game, viewer, id))
        .collect();
    let commander_damage = player
        .commander_damage
        .iter()
        .map(|(commander, amount)| {
            let name = game
                .object(*commander)
                .map(|object| object.name.to_string())
                .unwrap_or_else(|| format!("object {}", commander.0));
            (name, *amount)
        })
        .collect();
    PlayerView {
        seat: player.id.index(),
        name: player.name.clone(),
        life: player.life,
        mana_pool: ManaPoolView {
            white: player.mana_pool.white,
            blue: player.mana_pool.blue,
            black: player.mana_pool.black,
            red: player.mana_pool.red,
            green: player.mana_pool.green,
            colorless: player.mana_pool.colorless,
        },
        hand_count: player.hand.len(),
        library_count: player.library.len(),
        graveyard,
        command_zone,
        commander_damage,
    }
}

fn object_view(game: &GameState, viewer: PlayerId, id: ObjectId) -> ObjectView {
    let Some(object) = game.object(id) else {
        return ObjectView {
            id: id.0,
            name: format!("object {}", id.0),
            zone: "unknown".to_string(),
            owner: 0,
            controller: 0,
            tapped: false,
            is_commander: false,
            mana_cost: None,
            type_line: String::new(),
            power: None,
            toughness: None,
            counters: BTreeMap::new(),
        };
    };
    let controller = game.controller_of(object);
    let hidden = game.is_face_down(id) && controller != viewer;
    let counters = object
        .counters
        .counts()
        .iter()
        .map(|(counter, count)| (counter.description().into_owned(), *count))
        .collect();
    if hidden {
        return ObjectView {
            id: id.0,
            name: "Face-down permanent".to_string(),
            zone: object.zone.name().to_string(),
            owner: object.owner.index(),
            controller: controller.index(),
            tapped: game.is_tapped(id),
            is_commander: game.is_commander(id),
            mana_cost: None,
            type_line: "face-down".to_string(),
            power: None,
            toughness: None,
            counters,
        };
    }

    let mut type_words = Vec::new();
    type_words.extend(object.supertypes.iter().map(|value| value.name().to_string()));
    type_words.extend(object.card_types.iter().map(|value| value.name().to_string()));
    let mut type_line = type_words.join(" ");
    if !object.subtypes.is_empty() {
        let subtypes = object
            .subtypes
            .iter()
            .map(|value| value.display_name())
            .collect::<Vec<_>>()
            .join(" ");
        type_line = format!("{type_line} — {subtypes}");
    }

    let (power, toughness) = if object.zone == Zone::Battlefield {
        (game.current_power(id), game.current_toughness(id))
    } else {
        (None, None)
    };

    ObjectView {
        id: id.0,
        name: object.name.to_string(),
        zone: object.zone.name().to_string(),
        owner: object.owner.index(),
        controller: controller.index(),
        tapped: game.is_tapped(id),
        is_commander: game.is_commander(id),
        mana_cost: object.mana_cost.as_ref().map(|cost| format_mana_pips(cost.pips())),
        type_line,
        power,
        toughness,
        counters,
    }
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
    if parts.is_empty() { "0".to_string() } else { parts.join("") }
}

fn format_symbol(symbol: &ManaSymbol) -> String {
    match symbol {
        ManaSymbol::White => "W".to_string(),
        ManaSymbol::Blue => "U".to_string(),
        ManaSymbol::Black => "B".to_string(),
        ManaSymbol::Red => "R".to_string(),
        ManaSymbol::Green => "G".to_string(),
        ManaSymbol::Colorless => "C".to_string(),
        ManaSymbol::Generic(n) => n.to_string(),
        ManaSymbol::Snow => "S".to_string(),
        ManaSymbol::Life(n) => format!("P{n}"),
        ManaSymbol::X => "X".to_string(),
    }
}
