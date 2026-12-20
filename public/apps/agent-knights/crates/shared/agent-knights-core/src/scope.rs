use crate::ids::{GameId, SeatId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SeatScope {
    pub game_id: GameId,
    pub seat: SeatId,
}

impl SeatScope {
    pub const fn new(game_id: GameId, seat: SeatId) -> Self { Self { game_id, seat } }
}
