use std::collections::BTreeSet;

use agent_knights_core::{MessageId, MessageRoundId, MessageRoundTrigger, MessageRoundView, SeatId};
use chrono::{DateTime, Duration, Utc};

pub struct ActiveMessageRound {
    round_id: MessageRoundId,
    current_responder: SeatId,
    last_message_id: MessageId,
    expires_at: DateTime<Utc>,
    consecutive_passes: usize,
    generation: u64,
    expired_seats: BTreeSet<SeatId>,
    trigger: MessageRoundTrigger,
}

pub struct MessageTimer {
    pub round_id: MessageRoundId,
    pub generation: u64,
    pub seat: SeatId,
    pub message_id: MessageId,
    pub expires_at: DateTime<Utc>,
}

pub struct RoundAdvance {
    pub view: MessageRoundView,
    pub timer: MessageTimer,
}

pub enum RoundTransition {
    Closed,
    Advanced(RoundAdvance),
}

impl ActiveMessageRound {
    pub fn new(
        round_id: MessageRoundId,
        current_responder: SeatId,
        last_message_id: MessageId,
        expires_at: DateTime<Utc>,
        trigger: MessageRoundTrigger,
    ) -> Self {
        Self {
            round_id,
            current_responder,
            last_message_id,
            expires_at,
            consecutive_passes: 0,
            generation: 1,
            expired_seats: BTreeSet::new(),
            trigger,
        }
    }

    pub fn round_id(&self) -> MessageRoundId { self.round_id }

    pub fn current_responder(&self) -> SeatId { self.current_responder }

    pub fn is_expired(&self, seat: SeatId) -> bool { self.expired_seats.contains(&seat) }

    pub fn matches_timer(&self, round_id: MessageRoundId, generation: u64, seat: SeatId) -> bool {
        self.round_id == round_id && self.generation == generation && self.current_responder == seat
    }

    pub fn view(&self) -> MessageRoundView {
        MessageRoundView {
            round_id: self.round_id,
            current_responder: self.current_responder,
            last_message_id: self.last_message_id,
            expires_at: self.expires_at,
            trigger: self.trigger,
        }
    }

    pub fn first_advance(&self) -> RoundAdvance {
        RoundAdvance {
            view: self.view(),
            timer: self.timer(),
        }
    }

    /// A posted message moves the floor to `next` and resets the pass count.
    pub fn post_message(&mut self, next: SeatId, message_id: MessageId, expires_at: DateTime<Utc>) -> RoundAdvance {
        self.last_message_id = message_id;
        self.consecutive_passes = 0;
        self.move_to(next, expires_at)
    }

    pub fn pass(&mut self, seat_count: usize, next: Option<SeatId>, now: DateTime<Utc>, timeout: Duration) -> RoundTransition {
        self.consecutive_passes += 1;
        self.after_pass(seat_count, next, now, timeout)
    }

    pub fn expire(
        &mut self,
        seat: SeatId,
        seat_count: usize,
        next: Option<SeatId>,
        now: DateTime<Utc>,
        timeout: Duration,
    ) -> RoundTransition {
        self.expired_seats.insert(seat);
        self.consecutive_passes += 1;
        self.after_pass(seat_count, next, now, timeout)
    }

    fn after_pass(&mut self, seat_count: usize, next: Option<SeatId>, now: DateTime<Utc>, timeout: Duration) -> RoundTransition {
        match next {
            Some(next) if self.consecutive_passes < seat_count => RoundTransition::Advanced(self.move_to(next, now + timeout)),
            Some(_) | None => RoundTransition::Closed,
        }
    }

    fn move_to(&mut self, next: SeatId, expires_at: DateTime<Utc>) -> RoundAdvance {
        self.current_responder = next;
        self.expires_at = expires_at;
        self.generation += 1;
        self.expired_seats.remove(&next);
        RoundAdvance {
            view: self.view(),
            timer: self.timer(),
        }
    }

    fn timer(&self) -> MessageTimer {
        MessageTimer {
            round_id: self.round_id,
            generation: self.generation,
            seat: self.current_responder,
            message_id: self.last_message_id,
            expires_at: self.expires_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn seat(index: usize) -> SeatId { SeatId::from_index(index) }

    fn at(seconds: i64) -> DateTime<Utc> { Utc.timestamp_opt(seconds, 0).unwrap() }

    fn round() -> ActiveMessageRound {
        ActiveMessageRound::new(
            MessageRoundId::new(),
            seat(0),
            MessageId::from_raw(1),
            at(10),
            MessageRoundTrigger::Manual,
        )
    }

    #[test]
    fn post_message_advances_generation_and_clears_passes() {
        let mut round = round();
        let initial = round.first_advance();
        assert_eq!(initial.timer.generation, 1);

        let pass = round.pass(2, Some(seat(1)), at(1), Duration::seconds(5));
        let RoundTransition::Advanced(pass) = pass else {
            panic!("expected pass to advance");
        };
        assert_eq!(pass.timer.generation, 2);
        assert_eq!(pass.timer.seat, seat(1));

        let posted = round.post_message(seat(2), MessageId::from_raw(2), at(20));
        assert_eq!(posted.timer.generation, 3);
        assert_eq!(posted.timer.seat, seat(2));
        assert_eq!(posted.timer.message_id, MessageId::from_raw(2));
        assert!(!round.matches_timer(initial.timer.round_id, 1, seat(0)));
        assert!(round.matches_timer(posted.timer.round_id, 3, seat(2)));

        let close = round.pass(1, Some(seat(2)), at(2), Duration::seconds(5));
        assert!(match close {
            RoundTransition::Closed => true,
            RoundTransition::Advanced(_) => false,
        });
    }

    #[test]
    fn expire_marks_seat_expired_and_advances_or_closes() {
        let mut round = round();
        let expired = round.expire(seat(0), 2, Some(seat(1)), at(1), Duration::seconds(5));
        let RoundTransition::Advanced(advance) = expired else {
            panic!("expected expiry to advance");
        };
        assert!(round.is_expired(seat(0)));
        assert!(!round.is_expired(advance.timer.seat));
        assert_eq!(advance.view.current_responder, seat(1));

        let closed = round.expire(seat(1), 2, Some(seat(0)), at(2), Duration::seconds(5));
        assert!(match closed {
            RoundTransition::Closed => true,
            RoundTransition::Advanced(_) => false,
        });
    }

    #[test]
    fn closing_when_no_next_responder_exists() {
        let mut round = round();
        let closed = round.pass(2, None, at(1), Duration::seconds(5));
        assert!(match closed {
            RoundTransition::Closed => true,
            RoundTransition::Advanced(_) => false,
        });
    }
}
