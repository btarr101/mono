use agent_knights_core::{GameObjectId, SeatId, TargetView};
use ironsmith::{
    ObjectId, PlayerId,
    game_state::{GameState, Target},
};

pub fn player_name(game: &GameState, player: PlayerId) -> String {
    game.player(player)
        .map(|player| player.name.clone())
        .unwrap_or_else(|| format!("Seat {}", player.index() + 1))
}

pub fn object_name(game: &GameState, id: ObjectId) -> Option<String> { game.object(id).map(|object| object.name.to_string()) }

pub fn target_view(game: &GameState, target: Target) -> TargetView {
    match target {
        Target::Player(player) => TargetView::Player {
            seat: SeatId::from_index(player.index()),
            name: player_name(game, player),
        },
        Target::Object(id) => TargetView::Object {
            object_id: GameObjectId::from_raw(id.0),
            name: object_name(game, id).unwrap_or_else(|| format!("object {}", id.0)),
        },
    }
}
