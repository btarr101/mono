use std::{
    collections::BTreeSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use agent_knights_core::{
    CoreError, GameId, GameTimeline, HistoryEvent, HistoryPage, HistoryPageRequest, HistoryPayload, InMemoryGameTimeline,
    NewHistoryEvent, PaginationError, SeatId, SeatScope, SeatToken, Thought, ThoughtId, ThoughtPage, ThoughtPageRequest,
    ThoughtRecordOutcome, ThoughtRecorded, ThoughtStore, TokenConfig, TokenSigner, ViewerRole,
};
use agent_knights_thoughts::{ThoughtService, ThoughtServiceConfig};
use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};

struct TestService {
    service: ThoughtService,
    signer: TokenSigner,
    timeline: Arc<InMemoryGameTimeline>,
}

fn setup_with_store(thought_store: Option<Arc<dyn ThoughtStore>>) -> TestService {
    let signer = TokenSigner::ephemeral();
    let timeline = Arc::new(InMemoryGameTimeline::new());
    let service = ThoughtService::new(ThoughtServiceConfig {
        token_signer: signer.clone(),
        timeline: timeline.clone(),
        thought_store,
    });
    TestService {
        service,
        signer,
        timeline,
    }
}

fn setup() -> TestService { setup_with_store(None) }

fn seat_token(signer: &TokenSigner, game_id: GameId, seat: usize) -> SeatToken {
    signer.issue_seat(game_id, SeatId::from_index(seat)).unwrap()
}

#[test]
fn journal_accepts_only_seat_tokens() {
    let env = setup();
    let game_id = GameId::new();
    let seat = SeatId::from_index(1);

    let journal = env.service.journal(&seat_token(&env.signer, game_id, 1)).unwrap();
    assert_eq!(journal.scope(), SeatScope::new(game_id, seat));

    let spectator = env.signer.issue_spectator(game_id).unwrap();
    assert_eq!(
        env.service.journal(&SeatToken::new(spectator.as_str())).err(),
        Some(CoreError::WrongTokenScope)
    );

    let admin = env.signer.issue_admin(game_id).unwrap();
    assert_eq!(
        env.service.journal(&SeatToken::new(admin.as_str())).err(),
        Some(CoreError::WrongTokenScope)
    );

    assert_eq!(
        env.service.journal(&SeatToken::new("not-a-jwt")).err(),
        Some(CoreError::InvalidToken)
    );

    let expired_signer = TokenSigner::new(TokenConfig::ephemeral().with_ttl(Duration::seconds(-10)));
    let expired_service = ThoughtService::new(ThoughtServiceConfig {
        token_signer: expired_signer.clone(),
        timeline: env.timeline.clone(),
        thought_store: None,
    });
    let expired = seat_token(&expired_signer, game_id, 1);
    assert_eq!(expired_service.journal(&expired).err(), Some(CoreError::ExpiredToken));
}

#[tokio::test]
async fn seat_journals_are_isolated() {
    let env = setup();
    let game_id = GameId::new();
    let seat_one = env.service.journal(&seat_token(&env.signer, game_id, 0)).unwrap();
    let seat_two = env.service.journal(&seat_token(&env.signer, game_id, 1)).unwrap();

    let first = seat_one.record("alpha".to_owned()).await.unwrap();
    let second = seat_one.record("beta".to_owned()).await.unwrap();
    let other = seat_two.record("gamma".to_owned()).await.unwrap();

    assert_eq!(first.thought_id.raw(), 1);
    assert_eq!(second.thought_id.raw(), 2);
    assert_eq!(other.thought_id.raw(), 1);
    assert_eq!(first.seat, SeatId::from_index(0));
    assert_eq!(other.seat, SeatId::from_index(1));

    let seat_one_page = seat_one.entries(ThoughtPageRequest::first(10).unwrap()).await.unwrap();
    assert_eq!(
        seat_one_page
            .thoughts
            .iter()
            .map(|thought| thought.text.as_str())
            .collect::<Vec<_>>(),
        vec!["alpha", "beta"]
    );

    let seat_two_page = seat_two.entries(ThoughtPageRequest::first(10).unwrap()).await.unwrap();
    assert_eq!(
        seat_two_page
            .thoughts
            .iter()
            .map(|thought| thought.text.as_str())
            .collect::<Vec<_>>(),
        vec!["gamma"]
    );

    let reopened = env.service.journal(&seat_token(&env.signer, game_id, 0)).unwrap();
    assert_eq!(
        reopened
            .entries(ThoughtPageRequest::first(10).unwrap())
            .await
            .unwrap()
            .thoughts
            .len(),
        2
    );
}

#[tokio::test]
async fn recorded_thought_appears_on_shared_timeline_with_seat_visibility() {
    let env = setup();
    let game_id = GameId::new();
    let seat_one = SeatId::from_index(0);
    let seat_two = SeatId::from_index(1);
    let journal = env.service.journal(&seat_token(&env.signer, game_id, 0)).unwrap();

    let thought = journal.record("keep mana open".to_owned()).await.unwrap();
    let request = HistoryPageRequest { offset: 0, limit: 10 };

    let public = env
        .timeline
        .history_page(game_id, &request, ViewerRole::Public, None)
        .await
        .unwrap();
    assert!(public.events.is_empty());

    let own_seat = env
        .timeline
        .history_page(game_id, &request, ViewerRole::Seat, Some(seat_one))
        .await
        .unwrap();
    assert_eq!(own_seat.events.len(), 1);
    assert_eq!(
        own_seat.events[0].visibility,
        agent_knights_core::EventVisibility::Seat(seat_one)
    );
    match &own_seat.events[0].payload {
        HistoryPayload::ThoughtRecorded(recorded) => {
            assert_eq!(recorded.thought_id, thought.thought_id);
            assert_eq!(recorded.seat, seat_one);
            assert_eq!(recorded.text, "keep mana open");
            assert_eq!(recorded.created_at, thought.created_at);
        }
        HistoryPayload::Game(event) => panic!("unexpected game event: {event:?}"),
    }

    let other_seat = env
        .timeline
        .history_page(game_id, &request, ViewerRole::Seat, Some(seat_two))
        .await
        .unwrap();
    assert!(other_seat.events.is_empty());

    for role in [ViewerRole::Spectator, ViewerRole::Admin] {
        let full = env.timeline.history_page(game_id, &request, role, None).await.unwrap();
        assert_eq!(full.events.len(), 1);
    }
}

#[tokio::test]
async fn entries_paginate_chronologically_with_after_cursor() {
    let env = setup();
    let game_id = GameId::new();
    let journal = env.service.journal(&seat_token(&env.signer, game_id, 0)).unwrap();
    for index in 1..=5 {
        journal.record(format!("thought {index}")).await.unwrap();
    }

    let first = journal.entries(ThoughtPageRequest::first(2).unwrap()).await.unwrap();
    assert_eq!(
        first.thoughts.iter().map(|thought| thought.text.as_str()).collect::<Vec<_>>(),
        vec!["thought 1", "thought 2"]
    );
    assert_eq!(first.next.map(|id| id.raw()), Some(2));

    let second = journal
        .entries(ThoughtPageRequest::new(first.next, 2).unwrap())
        .await
        .unwrap();
    assert_eq!(
        second
            .thoughts
            .iter()
            .map(|thought| thought.text.as_str())
            .collect::<Vec<_>>(),
        vec!["thought 3", "thought 4"]
    );
    assert_eq!(second.next.map(|id| id.raw()), Some(4));

    let last = journal
        .entries(ThoughtPageRequest::new(second.next, 5).unwrap())
        .await
        .unwrap();
    assert_eq!(
        last.thoughts.iter().map(|thought| thought.text.as_str()).collect::<Vec<_>>(),
        vec!["thought 5"]
    );
    assert_eq!(last.next, None);

    assert_eq!(
        journal
            .entries(ThoughtPageRequest { after: None, limit: 0 })
            .await
            .unwrap_err(),
        CoreError::InvalidPagination(PaginationError::ZeroLimit)
    );
}

#[derive(Default)]
struct RecordingThoughtStore {
    thoughts: Mutex<Vec<Thought>>,
}

#[async_trait]
impl ThoughtStore for RecordingThoughtStore {
    async fn append_thought(&self, thought: &Thought) -> Result<(), CoreError> {
        self.thoughts.lock().unwrap().push(thought.clone());
        Ok(())
    }

    async fn thought_page(&self, scope: SeatScope, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        let page = ThoughtPageRequest::new(page.after, page.limit)?;
        let stored = self.thoughts.lock().unwrap();
        let mut thoughts: Vec<Thought> = stored
            .iter()
            .filter(|thought| thought.game_id == scope.game_id && thought.seat == scope.seat)
            .filter(|thought| page.after.map_or(true, |after| thought.thought_id.raw() > after.raw()))
            .cloned()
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
}

#[tokio::test]
async fn writes_through_to_thought_store_when_configured() {
    let store = Arc::new(RecordingThoughtStore::default());
    let env = setup_with_store(Some(store.clone()));
    let game_id = GameId::new();
    let journal = env.service.journal(&seat_token(&env.signer, game_id, 0)).unwrap();

    let thought = journal.record("remember this".to_owned()).await.unwrap();

    let stored = store.thoughts.lock().unwrap();
    assert_eq!(stored.as_slice(), &[thought]);
}

#[tokio::test]
async fn repeated_and_near_identical_thoughts_are_collapsed() {
    let env = setup();
    let game_id = GameId::new();
    let journal = env.service.journal(&seat_token(&env.signer, game_id, 0)).unwrap();

    let first = journal
        .record("Keep putting Wick's +1/+1 counters on the Snail Token.".to_owned())
        .await
        .unwrap();
    let exact = journal
        .record("Keep putting Wick's +1/+1 counters on the Snail Token.".to_owned())
        .await
        .unwrap();
    let near = journal
        .record("Keep putting Wick's +1/+1 counters on the Snail Token".to_owned())
        .await
        .unwrap();
    let distinct = journal
        .record("Attack the open blue player with everything next turn.".to_owned())
        .await
        .unwrap();

    assert_eq!(first.thought_id, exact.thought_id);
    assert_eq!(first.thought_id, near.thought_id);
    assert_eq!(distinct.thought_id.raw(), 2);
    let page = journal.entries(ThoughtPageRequest::first(10).unwrap()).await.unwrap();
    assert_eq!(page.thoughts.len(), 2);
}

async fn seed_thought(env: &TestService, game_id: GameId, seat: SeatId, id: u64, text: &str, age: Duration) {
    let created_at = chrono::Utc::now() - age;
    env.timeline
        .append(
            game_id,
            NewHistoryEvent::at_seat(
                created_at,
                seat,
                HistoryPayload::ThoughtRecorded(ThoughtRecorded {
                    thought_id: ThoughtId::from_raw(id),
                    seat,
                    text: text.to_owned(),
                    created_at,
                }),
            ),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn repeated_thoughts_after_their_windows_are_kept() {
    let env = setup();
    let game_id = GameId::new();
    let seat = SeatId::from_index(0);
    let journal = env.service.journal(&seat_token(&env.signer, game_id, 0)).unwrap();

    seed_thought(
        &env,
        game_id,
        seat,
        100,
        "Keep mana open for the blue player",
        Duration::seconds(200),
    )
    .await;
    let exact_after_window = journal.record("Keep mana open for the blue player".to_owned()).await.unwrap();
    assert_eq!(exact_after_window.thought_id, ThoughtId::from_raw(101));

    seed_thought(
        &env,
        game_id,
        seat,
        200,
        "Keep putting Wick's +1/+1 counters on the Snail Token.",
        Duration::seconds(90),
    )
    .await;
    let near_after_window = journal
        .record("Keep putting Wick's +1/+1 counters on the Snail Token".to_owned())
        .await
        .unwrap();
    assert_eq!(near_after_window.thought_id, ThoughtId::from_raw(102));
}

#[derive(Default)]
struct FailingThoughtStore {
    thoughts: Mutex<Vec<Thought>>,
    fail_next: AtomicBool,
}

#[async_trait]
impl ThoughtStore for FailingThoughtStore {
    async fn append_thought(&self, thought: &Thought) -> Result<(), CoreError> {
        if self.fail_next.swap(false, Ordering::SeqCst) {
            return Err(CoreError::Storage("storage unavailable".to_owned()));
        }
        self.thoughts.lock().unwrap().push(thought.clone());
        Ok(())
    }

    async fn thought_page(&self, scope: SeatScope, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        let page = ThoughtPageRequest::new(page.after, page.limit)?;
        let stored = self.thoughts.lock().unwrap();
        let mut thoughts: Vec<Thought> = stored
            .iter()
            .filter(|thought| thought.game_id == scope.game_id && thought.seat == scope.seat)
            .filter(|thought| page.after.map_or(true, |after| thought.thought_id.raw() > after.raw()))
            .cloned()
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
}

#[tokio::test]
async fn concurrent_records_serialize_ids_and_dedupe_same_seat() {
    let env = setup();
    let game_id = GameId::new();
    let journal = env.service.journal(&seat_token(&env.signer, game_id, 0)).unwrap();
    let mut tasks = Vec::new();
    for index in 0..8 {
        let journal = journal.clone();
        tasks.push(tokio::spawn(async move {
            journal.record(format!("distinct concurrent thought {index}")).await
        }));
    }
    let mut ids = BTreeSet::new();
    for task in tasks {
        let thought = task.await.unwrap().unwrap();
        ids.insert(thought.thought_id.raw());
    }
    assert_eq!(ids.into_iter().collect::<Vec<_>>(), (1..=8).collect::<Vec<_>>());
    let page = journal.entries(ThoughtPageRequest::first(20).unwrap()).await.unwrap();
    assert_eq!(page.thoughts.len(), 8);

    let (first, second) = tokio::join!(
        journal.record("same note from two concurrent writers".to_owned()),
        journal.record("same note from two concurrent writers".to_owned()),
    );
    assert_eq!(first.unwrap().thought_id, second.unwrap().thought_id);
    let page = journal.entries(ThoughtPageRequest::first(20).unwrap()).await.unwrap();
    assert_eq!(page.thoughts.len(), 9);
}

#[derive(Default)]
struct CombinedThoughtStore {
    thoughts: Mutex<Vec<Thought>>,
}

#[async_trait]
impl ThoughtStore for CombinedThoughtStore {
    async fn append_thought(&self, thought: &Thought) -> Result<(), CoreError> {
        self.thoughts.lock().unwrap().push(thought.clone());
        Ok(())
    }

    async fn record_thought(&self, thought: &Thought) -> Result<ThoughtRecordOutcome, CoreError> {
        self.thoughts.lock().unwrap().push(thought.clone());
        Ok(ThoughtRecordOutcome::Recorded)
    }

    async fn thought_page(&self, scope: SeatScope, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        let _ = ThoughtPageRequest::new(page.after, page.limit)?;
        let thoughts = self
            .thoughts
            .lock()
            .unwrap()
            .iter()
            .filter(|thought| thought.game_id == scope.game_id && thought.seat == scope.seat)
            .cloned()
            .collect();
        Ok(ThoughtPage { thoughts, next: None })
    }
}

#[tokio::test]
async fn combined_store_record_thought_skips_separate_timeline_append() {
    let store = Arc::new(CombinedThoughtStore::default());
    let env = setup_with_store(Some(store.clone() as Arc<dyn ThoughtStore>));
    let game_id = GameId::new();
    let journal = env.service.journal(&seat_token(&env.signer, game_id, 0)).unwrap();
    let thought = journal.record("atomic note".to_owned()).await.unwrap();
    assert_eq!(store.thoughts.lock().unwrap().as_slice(), &[thought]);
    let timeline_page = env
        .timeline
        .thoughts_page(
            SeatScope::new(game_id, SeatId::from_index(0)),
            &ThoughtPageRequest::first(10).unwrap(),
        )
        .await
        .unwrap();
    assert!(
        timeline_page.thoughts.is_empty(),
        "combined store owns the timeline write; service must not append a duplicate"
    );
}

#[tokio::test]
async fn partial_write_failure_burns_thought_id_and_keeps_retry_monotonic() {
    let store = Arc::new(FailingThoughtStore::default());
    store.fail_next.store(true, Ordering::SeqCst);
    let env = setup_with_store(Some(store.clone() as Arc<dyn ThoughtStore>));
    let game_id = GameId::new();
    let journal = env.service.journal(&seat_token(&env.signer, game_id, 0)).unwrap();

    let error = journal.record("first attempt".to_owned()).await.unwrap_err();
    assert_eq!(error, CoreError::Storage("storage unavailable".to_owned()));

    let second = journal.record("second attempt".to_owned()).await.unwrap();
    assert_eq!(second.thought_id, ThoughtId::from_raw(2));
    let stored = store.thoughts.lock().unwrap();
    assert_eq!(stored.as_slice(), &[second]);
}

struct GatedTimeline {
    inner: Arc<InMemoryGameTimeline>,
    blocked_scope: SeatScope,
    entered: Arc<tokio::sync::Notify>,
    gate: Arc<tokio::sync::Semaphore>,
}

#[async_trait]
impl GameTimeline for GatedTimeline {
    async fn append(&self, game_id: GameId, event: NewHistoryEvent) -> Result<HistoryEvent, CoreError> {
        self.inner.append(game_id, event).await
    }

    async fn history_page(
        &self,
        game_id: GameId,
        page: &HistoryPageRequest,
        role: ViewerRole,
        viewer_seat: Option<SeatId>,
    ) -> Result<HistoryPage, CoreError> {
        self.inner.history_page(game_id, page, role, viewer_seat).await
    }

    async fn thoughts_page(&self, scope: SeatScope, page: &ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        self.inner.thoughts_page(scope, page).await
    }

    async fn latest_thoughts(&self, scope: SeatScope, limit: usize) -> Result<Vec<Thought>, CoreError> {
        if scope == self.blocked_scope {
            self.entered.notify_one();
            let permit = self.gate.acquire().await.expect("gate permit");
            permit.forget();
        }
        self.inner.latest_thoughts(scope, limit).await
    }

    async fn latest_thought_id(&self, scope: SeatScope) -> Result<Option<ThoughtId>, CoreError> {
        self.inner.latest_thought_id(scope).await
    }

    async fn remove_events_after(&self, game_id: GameId, cutoff: DateTime<Utc>) -> Result<usize, CoreError> {
        self.inner.remove_events_after(game_id, cutoff).await
    }
}

#[tokio::test]
async fn blocked_seat_journal_does_not_block_other_seats_or_games() {
    let inner = Arc::new(InMemoryGameTimeline::new());
    let blocked_scope = SeatScope::new(GameId::new(), SeatId::from_index(0));
    let entered = Arc::new(tokio::sync::Notify::new());
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let timeline: Arc<dyn GameTimeline> = Arc::new(GatedTimeline {
        inner,
        blocked_scope,
        entered: entered.clone(),
        gate: gate.clone(),
    });
    let signer = TokenSigner::ephemeral();
    let service = ThoughtService::new(ThoughtServiceConfig {
        token_signer: signer.clone(),
        timeline,
        thought_store: None,
    });
    let blocked_journal = service.journal(&seat_token(&signer, blocked_scope.game_id, 0)).unwrap();
    let other_journal = service.journal(&seat_token(&signer, blocked_scope.game_id, 1)).unwrap();

    let entered_notify = entered.notified();
    let blocked_task = {
        let journal = blocked_journal.clone();
        tokio::spawn(async move { journal.record("blocked note".to_owned()).await })
    };
    entered_notify.await;

    let other = other_journal.record("other seat note".to_owned()).await.unwrap();
    assert_eq!(other.thought_id, ThoughtId::from_raw(1));
    assert!(!blocked_task.is_finished());

    gate.add_permits(1);
    let blocked = blocked_task.await.unwrap().unwrap();
    assert_eq!(blocked.thought_id, ThoughtId::from_raw(1));
}
