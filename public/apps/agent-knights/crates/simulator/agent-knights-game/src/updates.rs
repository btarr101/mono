use std::collections::VecDeque;

use agent_knights_core::{GameId, SeatId, UpdateCursor, UpdateEvent};

const EPOCH_SHIFT: u32 = 32;
const COUNTER_MASK: u64 = u32::MAX as u64;
/// Epochs are capped at 21 bits so a packed cursor stays within JavaScript's
/// safe integer range (2^53 - 1). Larger epochs get rounded by JSON/float64
/// clients (LLM tool calls, browsers) and replay stale batches after resume.
const MAX_EPOCH: u32 = (1 << 21) - 1;

/// Upper bound on retained update entries per game. A client whose cursor is
/// pruned past `can_resume_from` gets a fresh bootstrap batch instead of a gap.
pub const MAX_RETAINED_UPDATES: usize = 1024;

/// Pack an epoch and per-epoch counter into the raw cursor layout: the high 32
/// bits are the epoch and the low 32 bits are the monotonic update counter.
pub fn cursor_from_parts(epoch: u32, counter: u32) -> UpdateCursor {
    UpdateCursor::from_raw((u64::from(epoch) << EPOCH_SHIFT) | u64::from(counter))
}

pub fn cursor_epoch(cursor: UpdateCursor) -> u32 { u32::try_from(cursor.raw() >> EPOCH_SHIFT).unwrap_or(u32::MAX) }

pub fn cursor_counter(cursor: UpdateCursor) -> u32 { u32::try_from(cursor.raw() & COUNTER_MASK).unwrap_or(u32::MAX) }

/// Generate a fresh non-zero epoch for a resumed game so cursors issued by a
/// previous process incarnation never look current.
pub fn fresh_update_epoch() -> u32 {
    let bytes = GameId::new().as_uuid().into_bytes();
    let epoch = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) & MAX_EPOCH;
    match epoch {
        0 => 1,
        epoch => epoch,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateAudience {
    All,
    Seat(SeatId),
}

impl UpdateAudience {
    pub fn visible_to(&self, seat: SeatId) -> bool {
        match self {
            UpdateAudience::All => true,
            UpdateAudience::Seat(target) => *target == seat,
        }
    }
}

#[derive(Clone)]
pub struct StoredUpdate {
    pub cursor: UpdateCursor,
    pub audience: UpdateAudience,
    pub event: UpdateEvent,
}

pub struct UpdateLog {
    entries: VecDeque<StoredUpdate>,
    epoch: u32,
    counter: u32,
    pruned_through: u32,
    max_entries: usize,
}

impl Default for UpdateLog {
    fn default() -> Self { Self::with_epoch_and_limit(0, MAX_RETAINED_UPDATES) }
}

impl UpdateLog {
    pub fn new() -> Self { Self::default() }

    /// Resumed games get a fresh epoch in the high cursor bits so cursors issued
    /// by the previous server incarnation are always treated as stale.
    pub fn with_epoch(epoch: u32) -> Self { Self::with_epoch_and_limit(epoch, MAX_RETAINED_UPDATES) }

    pub fn with_epoch_and_limit(epoch: u32, max_entries: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            epoch,
            counter: 0,
            pruned_through: 0,
            max_entries: max_entries.max(1),
        }
    }

    pub fn epoch(&self) -> u32 { self.epoch }

    pub fn latest(&self) -> UpdateCursor { cursor_from_parts(self.epoch, self.counter) }

    pub fn is_current_epoch(&self, cursor: UpdateCursor) -> bool { cursor_epoch(cursor) == self.epoch }

    /// A cursor is resumable when it belongs to this epoch, isn't ahead of the
    /// log, and hasn't fallen behind entries that were pruned to stay bounded.
    pub fn can_resume_from(&self, cursor: UpdateCursor) -> bool {
        if !self.is_current_epoch(cursor) {
            return false;
        }
        let counter = cursor_counter(cursor);
        counter >= self.pruned_through && counter <= self.counter
    }

    pub fn append(&mut self, audience: UpdateAudience, event: UpdateEvent) -> UpdateCursor {
        let next_counter = match self.counter.checked_add(1) {
            Some(next_counter) => next_counter,
            None => {
                // 2^32 updates in one game shouldn't happen; if it ever does, bump
                // the epoch rather than reusing a cursor.
                self.epoch = self.epoch.wrapping_add(1);
                self.pruned_through = 0;
                1
            }
        };
        self.counter = next_counter;
        let cursor = cursor_from_parts(self.epoch, self.counter);
        self.entries.push_back(StoredUpdate { cursor, audience, event });
        while self.entries.len() > self.max_entries {
            if let Some(pruned) = self.entries.pop_front() {
                self.pruned_through = cursor_counter(pruned.cursor);
            }
        }
        cursor
    }

    pub fn events_after(&self, after: UpdateCursor, seat: SeatId) -> (Vec<UpdateEvent>, UpdateCursor) {
        let events = self
            .entries
            .iter()
            .filter(|entry| entry.cursor.raw() > after.raw() && entry.audience.visible_to(seat))
            .map(|entry| entry.event.clone())
            .collect();
        (events, self.latest())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use agent_knights_core::GameTerminal;

    use super::*;

    fn event() -> UpdateEvent {
        UpdateEvent::MessageRoundClosed {
            round_id: agent_knights_core::MessageRoundId::new(),
        }
    }

    #[test]
    fn cursor_parts_round_trip() {
        let cursor = cursor_from_parts(0x1234_5678, 42);
        assert_eq!(cursor_epoch(cursor), 0x1234_5678);
        assert_eq!(cursor_counter(cursor), 42);
        assert_eq!(cursor, cursor_from_parts(0x1234_5678, 42));
    }

    #[test]
    fn update_log_prunes_old_entries_and_reports_gap() {
        let mut log = UpdateLog::with_epoch_and_limit(7, 3);
        let seat = SeatId::from_index(0);
        let mut cursors = Vec::new();
        for _ in 0..5 {
            cursors.push(log.append(UpdateAudience::All, event()));
        }
        assert_eq!(log.latest(), cursors[4]);
        assert!(!log.can_resume_from(cursors[0]));
        assert!(log.can_resume_from(cursors[1]));
        assert!(log.can_resume_from(cursors[2]));
        assert!(log.can_resume_from(cursors[4]));
        assert!(!log.can_resume_from(cursor_from_parts(7, 6)));

        let (events, latest) = log.events_after(cursors[1], seat);
        assert_eq!(events.len(), 3);
        assert_eq!(latest, cursors[4]);
        let (events, latest) = log.events_after(cursors[2], seat);
        assert_eq!(events.len(), 2);
        assert_eq!(latest, cursors[4]);
        assert_eq!(log.epoch(), 7);
    }

    #[test]
    fn cursors_from_another_epoch_are_not_resumable() {
        let mut log = UpdateLog::with_epoch(9);
        let seat = SeatId::from_index(0);
        let cursor = log.append(UpdateAudience::All, event());
        assert!(log.can_resume_from(cursor));
        assert!(!log.can_resume_from(cursor_from_parts(8, 1)));
        let (events, latest) = log.events_after(cursor_from_parts(8, 1), seat);
        assert_eq!(events.len(), 1);
        assert_eq!(latest, cursor);
    }

    #[test]
    fn fresh_epoch_is_never_zero() {
        assert_ne!(fresh_update_epoch(), 0);
    }

    #[test]
    fn fresh_epoch_keeps_cursors_javascript_safe() {
        const JS_SAFE_INTEGER: u64 = (1 << 53) - 1;
        for _ in 0..64 {
            let epoch = fresh_update_epoch();
            assert!(epoch >= 1 && epoch <= MAX_EPOCH);
            let cursor = cursor_from_parts(epoch, u32::MAX);
            assert!(cursor.raw() <= JS_SAFE_INTEGER);
        }
    }

    #[test]
    fn events_after_shares_arc_payloads_between_polls() {
        let mut log = UpdateLog::with_epoch(1);
        let seat = SeatId::from_index(0);
        let terminal = Arc::new(GameTerminal::Aborted {
            error: "boom".to_owned(),
        });
        let cursor = log.append(UpdateAudience::All, UpdateEvent::GameFinished(terminal.clone()));
        let (first, _) = log.events_after(cursor_from_parts(1, 0), seat);
        let (second, _) = log.events_after(cursor_from_parts(1, 0), seat);
        assert_eq!(first.len(), 1);
        assert_eq!(second.len(), 1);
        match (&first[0], &second[0]) {
            (UpdateEvent::GameFinished(left), UpdateEvent::GameFinished(right)) => {
                assert!(Arc::ptr_eq(left, &terminal));
                assert!(Arc::ptr_eq(left, right));
            }
            other => panic!("unexpected events: {other:?}"),
        }
        assert!(cursor.raw() > 0);
    }
}
