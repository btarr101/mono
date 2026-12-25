use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::{
    error::CoreError,
    history::{HistoryEvent, HistoryPage, HistoryPayload, NewHistoryEvent, Thought, ThoughtPage},
    ids::{GameId, SeatId, ThoughtId, TimelineSeq},
    pagination::{HistoryPageRequest, ThoughtPageRequest, next_offset},
    roles::ViewerRole,
    scope::SeatScope,
};

#[async_trait]
pub trait GameTimeline: Send + Sync {
    async fn append(&self, game_id: GameId, event: NewHistoryEvent) -> Result<HistoryEvent, CoreError>;

    /// Append a batch of events in order. Stores should override this to
    /// commit the batch in one transaction/lock.
    async fn append_many(&self, game_id: GameId, events: Vec<NewHistoryEvent>) -> Result<Vec<HistoryEvent>, CoreError> {
        let mut stored = Vec::with_capacity(events.len());
        for event in events {
            stored.push(self.append(game_id, event).await?);
        }
        Ok(stored)
    }

    async fn history_page(
        &self,
        game_id: GameId,
        page: &HistoryPageRequest,
        role: ViewerRole,
        viewer_seat: Option<SeatId>,
    ) -> Result<HistoryPage, CoreError>;

    async fn thoughts_page(&self, scope: SeatScope, page: &ThoughtPageRequest) -> Result<ThoughtPage, CoreError>;

    /// Most recent thoughts for a seat in chronological order, up to `limit`.
    async fn latest_thoughts(&self, scope: SeatScope, limit: usize) -> Result<Vec<Thought>, CoreError>;

    async fn latest_thought_id(&self, scope: SeatScope) -> Result<Option<ThoughtId>, CoreError>;

    /// Remove journal/history entries recorded after `cutoff`. Used only to
    /// discard post-abort journal notes when recovering a legacy aborted game.
    async fn remove_events_after(&self, game_id: GameId, cutoff: DateTime<Utc>) -> Result<usize, CoreError>;
}

pub fn visible_history_events(events: &[HistoryEvent], role: ViewerRole, viewer_seat: Option<SeatId>) -> Vec<HistoryEvent> {
    events
        .iter()
        .filter(|event| event.visibility.is_visible_to(role, viewer_seat))
        .cloned()
        .collect()
}

#[derive(Default)]
struct GameHistoryLog {
    events: Vec<HistoryEvent>,
    last_seq: u64,
}

#[derive(Default)]
pub struct InMemoryGameTimeline {
    games: Mutex<HashMap<GameId, GameHistoryLog>>,
}

impl InMemoryGameTimeline {
    pub fn new() -> Self { Self::default() }

    fn lock_games(&self) -> Result<MutexGuard<'_, HashMap<GameId, GameHistoryLog>>, CoreError> {
        self.games
            .lock()
            .map_err(|_| CoreError::Storage("timeline lock poisoned".to_owned()))
    }
}

#[async_trait]
impl GameTimeline for InMemoryGameTimeline {
    async fn append(&self, game_id: GameId, event: NewHistoryEvent) -> Result<HistoryEvent, CoreError> {
        let mut games = self.lock_games()?;
        let log = games.entry(game_id).or_default();
        let next_seq = log
            .last_seq
            .checked_add(1)
            .ok_or_else(|| CoreError::Storage("timeline sequence overflow".to_owned()))?;
        log.last_seq = next_seq;
        let stored = HistoryEvent {
            seq: TimelineSeq::from_raw(next_seq),
            occurred_at: event.occurred_at,
            visibility: event.visibility,
            payload: event.payload,
        };
        log.events.push(stored.clone());
        Ok(stored)
    }

    async fn append_many(&self, game_id: GameId, events: Vec<NewHistoryEvent>) -> Result<Vec<HistoryEvent>, CoreError> {
        let mut games = self.lock_games()?;
        let log = games.entry(game_id).or_default();
        let mut stored = Vec::with_capacity(events.len());
        for event in events {
            let next_seq = log
                .last_seq
                .checked_add(1)
                .ok_or_else(|| CoreError::Storage("timeline sequence overflow".to_owned()))?;
            log.last_seq = next_seq;
            let event = HistoryEvent {
                seq: TimelineSeq::from_raw(next_seq),
                occurred_at: event.occurred_at,
                visibility: event.visibility,
                payload: event.payload,
            };
            log.events.push(event.clone());
            stored.push(event);
        }
        Ok(stored)
    }

    async fn history_page(
        &self,
        game_id: GameId,
        page: &HistoryPageRequest,
        role: ViewerRole,
        viewer_seat: Option<SeatId>,
    ) -> Result<HistoryPage, CoreError> {
        let page = HistoryPageRequest::new(page.offset, page.limit)?;
        let games = self.lock_games()?;
        let events = games.get(&game_id).map(|log| log.events.as_slice()).unwrap_or(&[]);
        let total = events
            .iter()
            .filter(|event| event.visibility.is_visible_to(role, viewer_seat))
            .count();
        let page_events = events
            .iter()
            .filter(|event| event.visibility.is_visible_to(role, viewer_seat))
            .skip(page.offset)
            .take(page.limit)
            .cloned()
            .collect();

        Ok(HistoryPage {
            events: page_events,
            total,
            next_offset: next_offset(total, page.offset, page.limit),
        })
    }

    async fn latest_thought_id(&self, scope: SeatScope) -> Result<Option<ThoughtId>, CoreError> {
        let games = self.lock_games()?;
        let events = games.get(&scope.game_id).map(|log| log.events.as_slice()).unwrap_or(&[]);
        Ok(events
            .iter()
            .filter_map(|event| match &event.payload {
                HistoryPayload::ThoughtRecorded(recorded) if recorded.seat == scope.seat => Some(recorded.thought_id),
                HistoryPayload::Game(_) | HistoryPayload::ThoughtRecorded(_) => None,
            })
            .max())
    }

    async fn thoughts_page(&self, scope: SeatScope, page: &ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        let page = ThoughtPageRequest::new(page.after, page.limit)?;
        let games = self.lock_games()?;
        let events = games.get(&scope.game_id).map(|log| log.events.as_slice()).unwrap_or(&[]);
        let mut thoughts: Vec<Thought> = events
            .iter()
            .filter_map(|event| match &event.payload {
                HistoryPayload::Game(_) => None,
                HistoryPayload::ThoughtRecorded(recorded) => match recorded.seat == scope.seat {
                    true => Some(Thought {
                        thought_id: recorded.thought_id,
                        game_id: scope.game_id,
                        seat: recorded.seat,
                        text: recorded.text.clone(),
                        created_at: recorded.created_at,
                    }),
                    false => None,
                },
            })
            .filter(|thought| page.after.map_or(true, |after| thought.thought_id.raw() > after.raw()))
            .take(page.limit + 1)
            .collect();
        let has_more = thoughts.len() > page.limit;
        thoughts.truncate(page.limit);
        let next = if has_more {
            thoughts.last().map(|thought| thought.thought_id)
        } else {
            None
        };
        Ok(ThoughtPage { thoughts, next })
    }

    async fn latest_thoughts(&self, scope: SeatScope, limit: usize) -> Result<Vec<Thought>, CoreError> {
        let games = self.lock_games()?;
        let events = games.get(&scope.game_id).map(|log| log.events.as_slice()).unwrap_or(&[]);
        let mut thoughts: Vec<Thought> = events
            .iter()
            .rev()
            .filter_map(|event| match &event.payload {
                HistoryPayload::Game(_) => None,
                HistoryPayload::ThoughtRecorded(recorded) if recorded.seat == scope.seat => Some(Thought {
                    thought_id: recorded.thought_id,
                    game_id: scope.game_id,
                    seat: recorded.seat,
                    text: recorded.text.clone(),
                    created_at: recorded.created_at,
                }),
                HistoryPayload::ThoughtRecorded(_) => None,
            })
            .take(limit)
            .collect();
        thoughts.reverse();
        Ok(thoughts)
    }

    async fn remove_events_after(&self, game_id: GameId, cutoff: DateTime<Utc>) -> Result<usize, CoreError> {
        let mut games = self.lock_games()?;
        let Some(log) = games.get_mut(&game_id) else {
            return Ok(0);
        };
        let before = log.events.len();
        log.events.retain(|event| event.occurred_at <= cutoff);
        Ok(before - log.events.len())
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;
    use crate::{
        error::PaginationError,
        history::{GameHistoryEvent, HistoryPayload, ThoughtRecorded},
        ids::ThoughtId,
        scope::SeatScope,
    };

    fn game_payload(summary: &str) -> HistoryPayload {
        HistoryPayload::Game(GameHistoryEvent {
            round: 1,
            turn: 1,
            phase: None,
            kind: "note".to_owned(),
            category: crate::history::HistoryEventCategory::Other,
            actor: None,
            object: None,
            source: None,
            summary: summary.to_owned(),
            amount: None,
            life: None,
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

    async fn append_public(timeline: &InMemoryGameTimeline, game_id: GameId, summary: &str) {
        timeline
            .append(game_id, NewHistoryEvent::public(Utc::now(), game_payload(summary)))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn append_assigns_monotonic_sequence_per_game() {
        let timeline = InMemoryGameTimeline::new();
        let game_a = GameId::new();
        let game_b = GameId::new();

        let a1 = timeline
            .append(game_a, NewHistoryEvent::public(Utc::now(), game_payload("a1")))
            .await
            .unwrap();
        let a2 = timeline
            .append(game_a, NewHistoryEvent::public(Utc::now(), game_payload("a2")))
            .await
            .unwrap();
        let b1 = timeline
            .append(game_b, NewHistoryEvent::public(Utc::now(), game_payload("b1")))
            .await
            .unwrap();

        assert_eq!(a1.seq, TimelineSeq::from_raw(1));
        assert_eq!(a2.seq, TimelineSeq::from_raw(2));
        assert_eq!(b1.seq, TimelineSeq::from_raw(1));
    }

    #[tokio::test]
    async fn history_page_paginates_with_offsets() {
        let timeline = InMemoryGameTimeline::new();
        let game_id = GameId::new();
        for summary in ["one", "two", "three", "four", "five"] {
            append_public(&timeline, game_id, summary).await;
        }

        let page = timeline
            .history_page(game_id, &HistoryPageRequest { offset: 1, limit: 2 }, ViewerRole::Public, None)
            .await
            .unwrap();
        assert_eq!(page.total, 5);
        assert_eq!(
            page.events.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(),
            vec![2, 3]
        );
        assert_eq!(page.next_offset, Some(3));

        let last = timeline
            .history_page(game_id, &HistoryPageRequest { offset: 4, limit: 2 }, ViewerRole::Public, None)
            .await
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
            .await
            .unwrap();
        assert!(past_end.events.is_empty());
        assert_eq!(past_end.total, 5);
        assert_eq!(past_end.next_offset, None);
    }

    #[tokio::test]
    async fn history_page_filters_by_role_before_paginating() {
        let timeline = InMemoryGameTimeline::new();
        let game_id = GameId::new();
        let seat_one = SeatId::from_index(0);
        let seat_two = SeatId::from_index(1);
        let now = Utc::now();

        timeline
            .append(game_id, NewHistoryEvent::public(now, game_payload("public")))
            .await
            .unwrap();
        timeline
            .append(game_id, NewHistoryEvent::at_seat(now, seat_one, game_payload("s1")))
            .await
            .unwrap();
        timeline
            .append(game_id, NewHistoryEvent::at_seat(now, seat_two, game_payload("s2")))
            .await
            .unwrap();
        timeline
            .append(game_id, NewHistoryEvent::full_only(now, game_payload("full")))
            .await
            .unwrap();
        timeline
            .append(
                game_id,
                NewHistoryEvent::at_seat(now, seat_one, thought_payload(seat_one, "secret")),
            )
            .await
            .unwrap();

        let request = HistoryPageRequest { offset: 0, limit: 10 };

        let public = timeline
            .history_page(game_id, &request, ViewerRole::Public, None)
            .await
            .unwrap();
        assert_eq!(public.total, 1);
        assert_eq!(public.events[0].seq.raw(), 1);

        let seat_one_page = timeline
            .history_page(game_id, &request, ViewerRole::Seat, Some(seat_one))
            .await
            .unwrap();
        assert_eq!(seat_one_page.total, 3);
        assert_eq!(
            seat_one_page.events.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(),
            vec![1, 2, 5]
        );

        let seat_two_page = timeline
            .history_page(game_id, &request, ViewerRole::Seat, Some(seat_two))
            .await
            .unwrap();
        assert_eq!(seat_two_page.total, 2);
        assert_eq!(
            seat_two_page.events.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(),
            vec![1, 3]
        );

        for role in [ViewerRole::Spectator, ViewerRole::Admin] {
            let full = timeline.history_page(game_id, &request, role, None).await.unwrap();
            assert_eq!(full.total, 5);
        }
    }

    #[tokio::test]
    async fn thoughts_page_filters_by_seat_and_paginates_by_thought_id() {
        let timeline = InMemoryGameTimeline::new();
        let game_id = GameId::new();
        let seat_one = SeatId::from_index(0);
        let seat_two = SeatId::from_index(1);
        let now = Utc::now();

        timeline
            .append(game_id, NewHistoryEvent::public(now, game_payload("game event")))
            .await
            .unwrap();
        for (thought_id, seat, text) in [
            (1, seat_one, "one"),
            (2, seat_two, "other"),
            (3, seat_one, "two"),
            (4, seat_one, "three"),
        ] {
            let payload = HistoryPayload::ThoughtRecorded(ThoughtRecorded {
                thought_id: ThoughtId::from_raw(thought_id),
                seat,
                text: text.to_owned(),
                created_at: now,
            });
            timeline
                .append(game_id, NewHistoryEvent::at_seat(now, seat, payload))
                .await
                .unwrap();
        }

        let scope = SeatScope::new(game_id, seat_one);
        let first = timeline
            .thoughts_page(scope, &ThoughtPageRequest::first(2).unwrap())
            .await
            .unwrap();
        assert_eq!(
            first.thoughts.iter().map(|thought| thought.text.as_str()).collect::<Vec<_>>(),
            vec!["one", "two"]
        );
        assert_eq!(first.next.map(|id| id.raw()), Some(3));

        let rest = timeline
            .thoughts_page(scope, &ThoughtPageRequest::new(first.next, 2).unwrap())
            .await
            .unwrap();
        assert_eq!(
            rest.thoughts.iter().map(|thought| thought.text.as_str()).collect::<Vec<_>>(),
            vec!["three"]
        );
        assert_eq!(rest.next, None);
        assert!(rest.thoughts.iter().all(|thought| thought.game_id == game_id));

        assert_eq!(
            timeline
                .thoughts_page(scope, &ThoughtPageRequest { after: None, limit: 0 })
                .await
                .unwrap_err(),
            CoreError::InvalidPagination(PaginationError::ZeroLimit)
        );
    }

    #[tokio::test]
    async fn zero_limit_page_is_rejected() {
        let timeline = InMemoryGameTimeline::new();
        let game_id = GameId::new();
        let error = timeline
            .history_page(game_id, &HistoryPageRequest { offset: 0, limit: 0 }, ViewerRole::Public, None)
            .await
            .unwrap_err();
        assert_eq!(error, CoreError::InvalidPagination(PaginationError::ZeroLimit));
    }

    #[tokio::test]
    async fn removing_events_does_not_reuse_timeline_sequences() {
        let timeline = InMemoryGameTimeline::new();
        let game_id = GameId::new();
        let base = Utc::now();
        for (offset, summary) in [(0, "one"), (1, "two"), (2, "three")] {
            timeline
                .append(
                    game_id,
                    NewHistoryEvent::public(base + chrono::Duration::seconds(offset), game_payload(summary)),
                )
                .await
                .unwrap();
        }

        let removed = timeline
            .remove_events_after(game_id, base + chrono::Duration::seconds(0))
            .await
            .unwrap();
        assert_eq!(removed, 2);

        let replayed = timeline
            .append(game_id, NewHistoryEvent::public(base, game_payload("replacement")))
            .await
            .unwrap();
        assert_eq!(replayed.seq, TimelineSeq::from_raw(4));

        let page = timeline
            .history_page(
                game_id,
                &HistoryPageRequest { offset: 0, limit: 10 },
                ViewerRole::Public,
                None,
            )
            .await
            .unwrap();
        assert_eq!(
            page.events.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(),
            vec![1, 4]
        );
    }
}
