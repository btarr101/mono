use std::{
    fmt::{self, Display, Formatter},
    str::FromStr,
};

use serde::{Serialize, Serializer};
use uuid::Uuid;

macro_rules! uuid_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(Uuid);

        impl $name {
            pub fn new() -> Self { Self(Uuid::new_v4()) }

            pub const fn from_uuid(value: Uuid) -> Self { Self(value) }

            pub const fn as_uuid(self) -> Uuid { self.0 }
        }

        impl Display for $name {
            fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result { self.0.fmt(f) }
        }

        impl FromStr for $name {
            type Err = uuid::Error;

            fn from_str(value: &str) -> Result<Self, Self::Err> { Uuid::parse_str(value).map(Self) }
        }
    };
}

macro_rules! u64_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u64);

        impl $name {
            pub const fn from_raw(raw: u64) -> Self { Self(raw) }

            pub const fn raw(self) -> u64 { self.0 }
        }

        impl Display for $name {
            fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result { self.0.fmt(f) }
        }

        impl FromStr for $name {
            type Err = std::num::ParseIntError;

            fn from_str(value: &str) -> Result<Self, Self::Err> { value.parse::<u64>().map(Self) }
        }
    };
}

uuid_id!(GameId, "Stable identifier for an Agent Knights game.");
uuid_id!(GameActionId, "Identifier for a pending game action or decision.");
uuid_id!(MessageRoundId, "Identifier for a message priority round.");

u64_id!(MessageId, "Monotonic identifier for a message on a game's board.");
u64_id!(ThoughtId, "Monotonic identifier for a thought within a seat scope.");
u64_id!(UpdateCursor, "Monotonic update cursor for a seat's update stream.");
u64_id!(TimelineSeq, "Monotonic sequence number for an event in a game timeline.");
u64_id!(GameObjectId, "Identifier for a game object in a state view.");

impl Serialize for GameObjectId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> { serializer.serialize_u64(self.0) }
}

/// Zero-based seat index within a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SeatId(usize);

impl SeatId {
    pub const fn from_index(index: usize) -> Self { Self(index) }

    pub const fn index(self) -> usize { self.0 }
}

impl Display for SeatId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result { self.0.fmt(f) }
}

impl Serialize for SeatId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let raw = u64::try_from(self.index()).map_err(|_| <S::Error as serde::ser::Error>::custom("seat index exceeds u64"))?;
        serializer.serialize_u64(raw)
    }
}

impl FromStr for SeatId {
    type Err = std::num::ParseIntError;

    fn from_str(value: &str) -> Result<Self, Self::Err> { value.parse::<usize>().map(Self) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_ids_round_trip_through_display() {
        let game_id = GameId::new();
        assert_eq!(GameId::from_str(&game_id.to_string()).unwrap(), game_id);

        let action_id = GameActionId::new();
        assert_eq!(GameActionId::from_str(&action_id.to_string()).unwrap(), action_id);

        let round_id = MessageRoundId::new();
        assert_eq!(MessageRoundId::from_str(&round_id.to_string()).unwrap(), round_id);
    }

    #[test]
    fn numeric_ids_round_trip_through_display() {
        let message_id = MessageId::from_raw(42);
        assert_eq!(message_id.raw(), 42);
        assert_eq!(MessageId::from_str(&message_id.to_string()).unwrap(), message_id);

        let thought_id = ThoughtId::from_raw(7);
        assert_eq!(ThoughtId::from_str(&thought_id.to_string()).unwrap(), thought_id);

        let cursor = UpdateCursor::from_raw(9);
        assert_eq!(UpdateCursor::from_str(&cursor.to_string()).unwrap(), cursor);

        let seq = TimelineSeq::from_raw(11);
        assert_eq!(TimelineSeq::from_str(&seq.to_string()).unwrap(), seq);

        let object_id = GameObjectId::from_raw(13);
        assert_eq!(GameObjectId::from_str(&object_id.to_string()).unwrap(), object_id);
    }

    #[test]
    fn seat_ids_round_trip_and_reject_non_numeric_values() {
        let seat = SeatId::from_index(3);
        assert_eq!(seat.index(), 3);
        assert_eq!(SeatId::from_str("3").unwrap(), seat);
        assert!(SeatId::from_str("third").is_err());
    }

    #[test]
    fn malformed_identifiers_fail_to_parse() {
        assert!(GameId::from_str("not-a-uuid").is_err());
        assert!(MessageId::from_str("-1").is_err());
    }
}
