use agent_knights_core::{SeatId, UpdateCursor, UpdateEvent};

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
    entries: Vec<StoredUpdate>,
    latest: UpdateCursor,
    epoch: u32,
}

impl Default for UpdateLog {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            latest: UpdateCursor::from_raw(0),
            epoch: 0,
        }
    }
}

impl UpdateLog {
    pub fn new() -> Self { Self::default() }

    /// Resumed games get a fresh epoch in the high cursor bits so cursors issued
    /// by the previous server incarnation are always treated as stale.
    pub fn with_epoch(epoch: u32) -> Self {
        Self {
            entries: Vec::new(),
            latest: UpdateCursor::from_raw((epoch as u64) << 32),
            epoch,
        }
    }

    pub fn latest(&self) -> UpdateCursor { self.latest }

    pub fn is_current_epoch(&self, cursor: UpdateCursor) -> bool { (cursor.raw() >> 32) == u64::from(self.epoch) }

    pub fn append(&mut self, audience: UpdateAudience, event: UpdateEvent) -> UpdateCursor {
        let cursor = UpdateCursor::from_raw(self.latest.raw() + 1);
        self.entries.push(StoredUpdate { cursor, audience, event });
        self.latest = cursor;
        cursor
    }

    pub fn events_after(&self, after: UpdateCursor, seat: SeatId) -> (Vec<UpdateEvent>, UpdateCursor) {
        let events = self
            .entries
            .iter()
            .filter(|entry| entry.cursor.raw() > after.raw() && entry.audience.visible_to(seat))
            .map(|entry| entry.event.clone())
            .collect();
        (events, self.latest)
    }
}
