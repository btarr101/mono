use std::sync::Arc;

use agent_knights_core::{
    AttackTargetView, AttackerView, BlockerView, CombatView, CommanderDamageView, FullGameState, FullPlayerHiddenState, GameId,
    GameObjectView, GameStateView, GameStatus, PendingGameAction, PublicGameState, PublicPlayerState, SeatGameState, SeatId,
    StackObjectView, TargetView,
};
use agent_knights_mtg::{EngineAttackTarget, EngineCombat, EngineSnapshot, EngineTarget};

pub const INITIAL_LIFE_TOTAL: i32 = 40;
pub const REDACTED_PERMANENT_NAME: &str = "Face-down permanent";
pub const REDACTED_SPELL_NAME: &str = "Face-down spell";
pub const REDACTED_TYPE_LINE: &str = "face-down";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StateViewer {
    Public,
    Seat(SeatId),
    Full,
}

impl StateViewer {
    fn hides_face_down(self, controller: SeatId) -> bool {
        match self {
            StateViewer::Public => true,
            StateViewer::Seat(seat) => seat != controller,
            StateViewer::Full => false,
        }
    }
}

pub fn public_state(game_id: GameId, status: GameStatus, snapshot: &EngineSnapshot) -> PublicGameState {
    build_public(game_id, status, snapshot, StateViewer::Public)
}

pub fn public_state_for_seat(game_id: GameId, status: GameStatus, snapshot: &EngineSnapshot, seat: SeatId) -> PublicGameState {
    build_public(game_id, status, snapshot, StateViewer::Seat(seat))
}

pub fn seat_state(
    game_id: GameId,
    status: GameStatus,
    snapshot: &EngineSnapshot,
    seat: SeatId,
    pending: Option<&PendingGameAction>,
) -> SeatGameState {
    let hand = snapshot
        .players
        .iter()
        .find(|player| player.public.seat == seat)
        .map(|player| Arc::clone(&player.hand))
        .unwrap_or_else(|| Arc::from([]));
    SeatGameState {
        seat,
        public: public_state_for_seat(game_id, status, snapshot, seat),
        hand,
        pending_game_action: pending.cloned().filter(|action| action.seat == seat),
    }
}

pub fn full_state(
    game_id: GameId,
    status: GameStatus,
    snapshot: &EngineSnapshot,
    pending: Option<&PendingGameAction>,
    seed: Option<u64>,
) -> FullGameState {
    let hidden = snapshot
        .players
        .iter()
        .map(|player| FullPlayerHiddenState {
            seat: player.public.seat,
            hand: Arc::clone(&player.hand),
            library: Arc::clone(&player.library),
        })
        .collect();
    FullGameState {
        public: build_public(game_id, status, snapshot, StateViewer::Full),
        hidden,
        pending_game_action: pending.cloned(),
        seed,
    }
}

pub fn empty_public_state(
    game_id: GameId,
    status: GameStatus,
    seats: &[agent_knights_core::SeatMetadata],
    round: u32,
    turn: u32,
    phase: &str,
    step: Option<&str>,
    active_seat: Option<SeatId>,
    priority_seat: Option<SeatId>,
) -> PublicGameState {
    let players = seats
        .iter()
        .map(|seat| PublicPlayerState {
            seat: seat.seat,
            player_name: seat.player_name.clone(),
            eliminated: false,
            life: INITIAL_LIFE_TOTAL,
            hand_size: 0,
            library_size: 0,
            graveyard: Vec::new(),
            exile: Vec::new(),
            command_zone: Vec::new(),
            poison_counters: 0,
            commander_damage: Vec::<CommanderDamageView>::new(),
        })
        .collect();
    PublicGameState {
        game_id,
        status,
        round,
        turn,
        phase: phase.to_owned(),
        step: step.map(str::to_owned),
        active_seat,
        priority_seat,
        players,
        battlefield: Vec::new(),
        stack: Vec::new(),
        combat: None,
    }
}

fn build_public(game_id: GameId, status: GameStatus, snapshot: &EngineSnapshot, viewer: StateViewer) -> PublicGameState {
    let players = snapshot
        .players
        .iter()
        .map(|player| {
            let mut public = player.public.clone();
            public.graveyard = public
                .graveyard
                .into_iter()
                .map(|object| redact_object(object, viewer))
                .collect();
            public.exile = public.exile.into_iter().map(|object| redact_object(object, viewer)).collect();
            public.command_zone = public
                .command_zone
                .into_iter()
                .map(|object| redact_object(object, viewer))
                .collect();
            public
        })
        .collect();

    let battlefield = snapshot
        .battlefield
        .iter()
        .cloned()
        .map(|object| redact_object(object, viewer))
        .collect();

    let stack = snapshot
        .stack
        .iter()
        .map(|entry| {
            let redacted_face_down = entry.face_down && viewer.hides_face_down(entry.controller);
            let name = if redacted_face_down {
                REDACTED_SPELL_NAME.to_owned()
            } else {
                entry.name.clone()
            };
            let ability_text = if redacted_face_down {
                None
            } else {
                entry.ability_text.clone()
            };
            let targets = entry
                .targets
                .iter()
                .map(|target| match target {
                    EngineTarget::Player { seat, name } => TargetView::Player {
                        seat: *seat,
                        name: name.clone(),
                    },
                    EngineTarget::Object { object_id, name } => TargetView::Object {
                        object_id: *object_id,
                        name: name.clone(),
                    },
                })
                .collect();
            StackObjectView {
                object_id: entry.object_id,
                name,
                ability_text,
                controller: entry.controller,
                is_ability: entry.is_ability,
                targets,
            }
        })
        .collect();

    let combat = snapshot.combat.as_ref().map(combat_view);

    PublicGameState {
        game_id,
        status,
        round: snapshot.round,
        turn: snapshot.turn,
        phase: snapshot.phase.clone(),
        step: snapshot.step.clone(),
        active_seat: snapshot.active_seat,
        priority_seat: snapshot.priority_seat,
        players,
        battlefield,
        stack,
        combat,
    }
}

fn redact_object(mut object: GameObjectView, viewer: StateViewer) -> GameObjectView {
    if object.face_down && viewer.hides_face_down(object.controller) {
        object.name = REDACTED_PERMANENT_NAME.to_owned();
        object.mana_cost = None;
        object.type_line = REDACTED_TYPE_LINE.to_owned();
        object.power = None;
        object.toughness = None;
        object.buffs.clear();
    }
    object
}

fn combat_view(combat: &EngineCombat) -> CombatView {
    let attackers = combat
        .attackers
        .iter()
        .filter_map(|attacker| match attacker.target.as_ref()? {
            EngineAttackTarget::Player { seat, name } => Some(AttackerView {
                creature: attacker.creature,
                target: AttackTargetView::Player {
                    seat: *seat,
                    name: name.clone(),
                },
            }),
            EngineAttackTarget::Planeswalker { object_id, name } => Some(AttackerView {
                creature: attacker.creature,
                target: AttackTargetView::Planeswalker {
                    object_id: *object_id,
                    name: name.clone(),
                },
            }),
            EngineAttackTarget::Battle { object_id, name } => Some(AttackerView {
                creature: attacker.creature,
                target: AttackTargetView::Battle {
                    object_id: *object_id,
                    name: name.clone(),
                },
            }),
        })
        .collect();
    let blockers = combat
        .blockers
        .iter()
        .map(|blocker| BlockerView {
            blocker: blocker.blocker,
            attacker: blocker.attacker,
        })
        .collect();
    CombatView {
        attacking_seat: combat.attacking_seat,
        attackers,
        blockers,
    }
}

pub fn state_view_for_public(game_id: GameId, status: GameStatus, snapshot: Option<&EngineSnapshot>) -> GameStateView {
    match snapshot {
        Some(snapshot) => GameStateView::Public(public_state(game_id, status, snapshot)),
        None => GameStateView::Public(PublicGameState {
            game_id,
            status,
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
        }),
    }
}

#[cfg(test)]
mod tests {
    use agent_knights_core::{GameObjectId, GameObjectView, PublicPlayerState, ZoneKind};
    use agent_knights_mtg::EnginePlayer;

    use super::*;

    fn object(object_id: u64, name: &str, zone: ZoneKind) -> GameObjectView {
        GameObjectView {
            object_id: GameObjectId::from_raw(object_id),
            name: name.to_owned(),
            zone,
            owner: SeatId::from_index(0),
            controller: SeatId::from_index(0),
            tapped: false,
            face_down: false,
            is_commander: false,
            mana_cost: None,
            type_line: "Card".to_owned(),
            power: None,
            toughness: None,
            counters: Default::default(),
            attached_to: None,
            attachments: Vec::new(),
            buffs: Vec::new(),
            command_tax: 0,
        }
    }

    fn snapshot() -> EngineSnapshot {
        EngineSnapshot {
            players: vec![EnginePlayer {
                public: PublicPlayerState {
                    seat: SeatId::from_index(0),
                    player_name: "Alice".to_owned(),
                    eliminated: false,
                    life: 40,
                    hand_size: 1,
                    library_size: 1,
                    graveyard: Vec::new(),
                    exile: Vec::new(),
                    command_zone: Vec::new(),
                    poison_counters: 0,
                    commander_damage: Vec::new(),
                },
                hand: vec![object(1, "hand card", ZoneKind::Hand)].into(),
                library: vec![object(2, "library card", ZoneKind::Library)].into(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn state_views_share_snapshot_hand_and_library_slices() {
        let snapshot = snapshot();
        let hand = Arc::clone(&snapshot.players[0].hand);
        let library = Arc::clone(&snapshot.players[0].library);

        let seat = seat_state(GameId::new(), GameStatus::Running, &snapshot, SeatId::from_index(0), None);
        assert!(Arc::ptr_eq(&seat.hand, &hand));

        let full = full_state(GameId::new(), GameStatus::Running, &snapshot, None, None);
        assert!(Arc::ptr_eq(&full.hidden[0].hand, &hand));
        assert!(Arc::ptr_eq(&full.hidden[0].library, &library));
    }
}
