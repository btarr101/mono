use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};

use crate::{
    error::{CoreError, PaginationError},
    history::{HistoryEvent, HistoryPage, NewHistoryEvent},
    ids::{GameId, SeatId, TimelineSeq},
    pagination::{HistoryPageRequest, next_offset},
    roles::ViewerRole,
};

pub trait GameTimeline: Send + Sync {
    fn append(&self, game_id: GameId, event: NewHistoryEvent) -> Result<HistoryEvent, CoreError>;

    fn history_page(
        &self,
        game_id: GameId,
        page: &HistoryPageRequest,
        role: ViewerRole,
        viewer_seat: Option<SeatId>,
    ) -> Result<HistoryPage, CoreError>;
}

pub fn visible_history_events(events: &[HistoryEvent], role: ViewerRole, viewer_seat: Option<SeatId>) -> Vec<HistoryEvent> {
    events
        .iter()
        .filter(|event| event.visibility.is_visible_to(role, viewer_seat))
        .cloned()
        .collect()
}

#[derive(Default)]
pub struct InMemoryGameTimeline {
    games: Mutex<HashMap<GameId, Vec<HistoryEvent>>>,
}

impl InMemoryGameTimeline {
    pub fn new() -> Self { Self::default() }

    fn lock_games(&self) -> Result<MutexGuard<'_, HashMap<GameId, Vec<HistoryEvent>>>, CoreError> {
        self.games
            .lock()
            .map_err(|_| CoreError::Storage("timeline lock poisoned".to_owned()))
    }
}

impl GameTimeline for InMemoryGameTimeline {
    fn append(&self, game_id: GameId, event: NewHistoryEvent) -> Result<HistoryEvent, CoreError> {
        let mut games = self.lock_games()?;
        let events = games.entry(game_id).or_default();
        let seq = TimelineSeq::from_raw(events.len() as u64 + 1);
        let stored = HistoryEvent {
            seq,
            occurred_at: event.occurred_at,
            visibility: event.visibility,
            payload: event.payload,
        };
        events.push(stored.clone());
        Ok(stored)
    }

    fn history_page(
        &self,
        game_id: GameId,
        page: &HistoryPageRequest,
        role: ViewerRole,
        viewer_seat: Option<SeatId>,
    ) -> Result<HistoryPage, CoreError> {
        if page.limit == 0 {
            return Err(CoreError::InvalidPagination(PaginationError::ZeroLimit));
        }

        let games = self.lock_games()?;
        let events = games.get(&game_id).map(Vec::as_slice).unwrap_or(&[]);
        let visible = visible_history_events(events, role, viewer_seat);
        let total = visible.len();
        let page_events = visible.into_iter().skip(page.offset).take(page.limit).collect();

        Ok(HistoryPage {
            events: page_events,
            total,
            next_offset: next_offset(total, page.offset, page.limit),
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;
    use crate::{
        history::{GameHistoryEvent, HistoryPayload, ThoughtRecorded},
        ids::ThoughtId,
    };

    fn game_payload(summary: &str) -> HistoryPayload {
        HistoryPayload::Game(GameHistoryEvent {
            turn: 1,
            phase: None,
            kind: "note".to_owned(),
            actor: None,
            object: None,
            source: None,
            summary: summary.to_owned(),
        })
    }

    fn thought_payload(seat: SeatId, text: &str) -> HistoryPayload {
        HistoryPayload::ThoughtRecorded(ThoughtRecorded {
            thought_id: ThoughtId::from_raw(1),
            seat,
            text: text.to_owned(),
            created_at: Utc::now(),
        })
    }

    fn append_public(timeline: &InMemoryGameTimeline, game_id: GameId, summary: &str) {
        timeline
            .append(game_id, NewHistoryEvent::public(Utc::now(), game_payload(summary)))
            .unwrap();
    }

    #[test]
    fn append_assigns_monotonic_sequence_per_game() {
        let timeline = InMemoryGameTimeline::new();
        let game_a = GameId::new();
        let game_b = GameId::new();

        let a1 = timeline
            .append(game_a, NewHistoryEvent::public(Utc::now(), game_payload("a1")))
            .unwrap();
        let a2 = timeline
            .append(game_a, NewHistoryEvent::public(Utc::now(), game_payload("a2")))
            .unwrap();
        let b1 = timeline
            .append(game_b, NewHistoryEvent::public(Utc::now(), game_payload("b1")))
            .unwrap();

        assert_eq!(a1.seq, TimelineSeq::from_raw(1));
        assert_eq!(a2.seq, TimelineSeq::from_raw(2));
        assert_eq!(b1.seq, TimelineSeq::from_raw(1));
    }

    #[test]
    fn history_page_paginates_with_offsets() {
        let timeline = InMemoryGameTimeline::new();
        let game_id = GameId::new();
        for summary in ["one", "two", "three", "four", "five"] {
            append_public(&timeline, game_id, summary);
        }

        let page = timeline
            .history_page(game_id, &HistoryPageRequest { offset: 1, limit: 2 }, ViewerRole::Public, None)
            .unwrap();
        assert_eq!(page.total, 5);
        assert_eq!(
            page.events.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(),
            vec![2, 3]
        );
        assert_eq!(page.next_offset, Some(3));

        let last = timeline
            .history_page(game_id, &HistoryPageRequest { offset: 4, limit: 2 }, ViewerRole::Public, None)
            .unwrap();
        assert_eq!(last.events.len(), 1);
        assert_eq!(last.next_offset, None);

        let past_end = timeline
            .history_page(
                game_id,
                &HistoryPageRequest { offset: 10, limit: 2 },
                ViewerRole::Public,
                None,
            )
            .unwrap();
        assert!(past_end.events.is_empty());
        assert_eq!(past_end.total, 5);
        assert_eq!(past_end.next_offset, None);
    }

    #[test]
    fn history_page_filters_by_role_before_paginating() {
        let timeline = InMemoryGameTimeline::new();
        let game_id = GameId::new();
        let seat_one = SeatId::from_index(0);
        let seat_two = SeatId::from_index(1);
        let now = Utc::now();

        timeline
            .append(game_id, NewHistoryEvent::public(now, game_payload("public")))
            .unwrap();
        timeline
            .append(game_id, NewHistoryEvent::at_seat(now, seat_one, game_payload("s1")))
            .unwrap();
        timeline
            .append(game_id, NewHistoryEvent::at_seat(now, seat_two, game_payload("s2")))
            .unwrap();
        timeline
            .append(game_id, NewHistoryEvent::full_only(now, game_payload("full")))
            .unwrap();
        timeline
            .append(
                game_id,
                NewHistoryEvent::at_seat(now, seat_one, thought_payload(seat_one, "secret")),
            )
            .unwrap();

        let request = HistoryPageRequest { offset: 0, limit: 10 };

        let public = timeline.history_page(game_id, &request, ViewerRole::Public, None).unwrap();
        assert_eq!(public.total, 1);
        assert_eq!(public.events[0].seq.raw(), 1);

        let seat_one_page = timeline
            .history_page(game_id, &request, ViewerRole::Seat, Some(seat_one))
            .unwrap();
        assert_eq!(seat_one_page.total, 3);
        assert_eq!(
            seat_one_page.events.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(),
            vec![1, 2, 5]
        );

        let seat_two_page = timeline
            .history_page(game_id, &request, ViewerRole::Seat, Some(seat_two))
            .unwrap();
        assert_eq!(seat_two_page.total, 2);
        assert_eq!(
            seat_two_page.events.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(),
            vec![1, 3]
        );

        for role in [ViewerRole::Spectator, ViewerRole::Admin] {
            let full = timeline.history_page(game_id, &request, role, None).unwrap();
            assert_eq!(full.total, 5);
        }
    }

    #[test]
    fn zero_limit_page_is_rejected() {
        let timeline = InMemoryGameTimeline::new();
        let game_id = GameId::new();
        let error = timeline
            .history_page(game_id, &HistoryPageRequest { offset: 0, limit: 0 }, ViewerRole::Public, None)
            .unwrap_err();
        assert_eq!(error, CoreError::InvalidPagination(PaginationError::ZeroLimit));
    }
}
