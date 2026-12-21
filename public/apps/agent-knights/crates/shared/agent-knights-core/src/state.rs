use std::{collections::BTreeMap, sync::Arc};

use crate::{
    actions::PendingGameAction,
    ids::{GameId, GameObjectId, SeatId},
    metadata::GameStatus,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetView {
    Player { seat: SeatId, name: String },
    Object { object_id: GameObjectId, name: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttackTargetView {
    Player { seat: SeatId, name: String },
    Planeswalker { object_id: GameObjectId, name: String },
    Battle { object_id: GameObjectId, name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneKind {
    Battlefield,
    Stack,
    Graveyard,
    Exile,
    Command,
    Hand,
    Library,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentTargetView {
    Object { object_id: GameObjectId },
    Player { seat: SeatId },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameObjectView {
    pub object_id: GameObjectId,
    pub name: String,
    pub zone: ZoneKind,
    pub owner: SeatId,
    pub controller: SeatId,
    pub tapped: bool,
    pub face_down: bool,
    pub is_commander: bool,
    pub mana_cost: Option<String>,
    pub type_line: String,
    pub power: Option<i32>,
    pub toughness: Option<i32>,
    pub counters: BTreeMap<String, u32>,
    pub attached_to: Option<AttachmentTargetView>,
    pub attachments: Vec<GameObjectId>,
    pub buffs: Vec<String>,
    pub command_tax: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackObjectView {
    pub object_id: GameObjectId,
    pub name: String,
    pub ability_text: Option<String>,
    pub controller: SeatId,
    pub is_ability: bool,
    pub targets: Vec<TargetView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommanderDamageView {
    pub from_seat: SeatId,
    pub damage: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicPlayerState {
    pub seat: SeatId,
    pub player_name: String,
    pub eliminated: bool,
    pub life: i32,
    pub hand_size: usize,
    pub library_size: usize,
    pub graveyard: Vec<GameObjectView>,
    pub exile: Vec<GameObjectView>,
    pub command_zone: Vec<GameObjectView>,
    pub poison_counters: u32,
    pub commander_damage: Vec<CommanderDamageView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttackerView {
    pub creature: GameObjectId,
    pub target: AttackTargetView,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockerView {
    pub blocker: GameObjectId,
    pub attacker: GameObjectId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatView {
    pub attacking_seat: Option<SeatId>,
    pub attackers: Vec<AttackerView>,
    pub blockers: Vec<BlockerView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicGameState {
    pub game_id: GameId,
    pub status: GameStatus,
    pub round: u32,
    pub turn: u32,
    pub phase: String,
    pub step: Option<String>,
    pub active_seat: Option<SeatId>,
    pub priority_seat: Option<SeatId>,
    pub players: Vec<PublicPlayerState>,
    pub battlefield: Vec<GameObjectView>,
    pub stack: Vec<StackObjectView>,
    pub combat: Option<CombatView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatGameState {
    pub seat: SeatId,
    pub public: PublicGameState,
    pub hand: Arc<[GameObjectView]>,
    pub pending_game_action: Option<PendingGameAction>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FullPlayerHiddenState {
    pub seat: SeatId,
    pub hand: Arc<[GameObjectView]>,
    pub library: Arc<[GameObjectView]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FullGameState {
    pub public: PublicGameState,
    pub hidden: Vec<FullPlayerHiddenState>,
    pub pending_game_action: Option<PendingGameAction>,
    pub seed: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameStateView {
    Public(PublicGameState),
    Seat(SeatGameState),
    Full(FullGameState),
}

impl GameStateView {
    pub fn game_id(&self) -> GameId {
        match self {
            GameStateView::Public(state) => state.game_id,
            GameStateView::Seat(state) => state.public.game_id,
            GameStateView::Full(state) => state.public.game_id,
        }
    }
}
