use std::{
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use agent_knights_core::{
    CommittedGameAction, CoreError, EventVisibility, GameActionId, GameActionPayload, GameHistoryEvent, GameId, GameMessage,
    GameMetadata, GameObjectId, GameOutcome, GameRecord, GameSetup, GameStore, GameTerminal, GameTimeline, HistoryEvent,
    HistoryPageRequest, HistoryPayload, ListGamesRequest, ManaPaymentAction, ManaPaymentInput, MessageId, MessagePageRequest,
    MessageStore, NarrationSettings, NewHistoryEvent, PaginationError, PriorityPromptPolicy, SeatId, SeatMetadata, SeatScope,
    SeatSetup, SimulatorRevision, Thought, ThoughtId, ThoughtPageRequest, ThoughtRecordOutcome, ThoughtRecorded, ThoughtStore,
    ViewerRole,
};
use agent_knights_store::{MemoryStore, PostgresStore, SqliteStore};
use chrono::{DateTime, Duration, Utc};
use rusqlite::Connection;

fn game_id(raw: u128) -> GameId { GameId::from_str(&format!("00000000-0000-0000-0000-{raw:012x}")).unwrap() }

fn timestamp(seconds: i64, nanos: u32) -> DateTime<Utc> { DateTime::from_timestamp(seconds, nanos).unwrap() }

fn game_payload(summary: &str) -> HistoryPayload {
    HistoryPayload::Game(GameHistoryEvent {
        round: 1,
        turn: 3,
        phase: Some("main_1".to_owned()),
        kind: "cast".to_owned(),
        category: agent_knights_core::HistoryEventCategory::Other,
        actor: Some(SeatId::from_index(2)),
        object: Some("Sol Ring".to_owned()),
        source: Some("hand".to_owned()),
        summary: summary.to_owned(),
        amount: None,
        life: None,
    })
}

fn thought_payload(thought_id: u64, seat: SeatId, text: &str, created_at: DateTime<Utc>) -> HistoryPayload {
    HistoryPayload::ThoughtRecorded(ThoughtRecorded {
        thought_id: ThoughtId::from_raw(thought_id),
        seat,
        text: text.to_owned(),
        created_at,
    })
}

fn sample_record(game_id: GameId, created_at: DateTime<Utc>, name: &str, terminal: Option<GameTerminal>) -> GameRecord {
    let seat = SeatId::from_index(0);
    GameRecord {
        metadata: GameMetadata {
            game_id,
            terminal,
            round: 2,
            turn: 7,
            phase: "main_1".to_owned(),
            step: Some("precombat_main".to_owned()),
            active_seat: Some(seat),
            priority_seat: Some(SeatId::from_index(1)),
            pending_seat: Some(seat),
            seats: vec![SeatMetadata {
                seat,
                player_name: name.to_owned(),
                deck_name: format!("{name} deck"),
                commanders: vec!["Isamaru, Hound of Konda".to_owned()],
            }],
            created_at,
            updated_at: created_at + Duration::seconds(5),
        },
        setup: GameSetup {
            seats: vec![SeatSetup {
                deck: "1 Isamaru, Hound of Konda\n98 Plains".to_owned(),
                deck_name: Some("Isamaru".to_owned()),
                player_name: Some(name.to_owned()),
                greeting: None,
                silent: false,
                deck_source: None,
                agent: Default::default(),
            }],
            base_seed: Some(42),
            max_turns: Some(50),
            message_timeout: Some(Duration::milliseconds(1500)),
            action_timeout: Some(Duration::seconds(120)),
            table_talk: None,
            tts: Some(NarrationSettings::Enabled {
                speed: Some(1.6),
                instructions: Some("dramatic".to_owned()),
            }),
            priority_prompt_policy: Some(PriorityPromptPolicy::SkipEmptyStackPasses),
            simulator_revision: Some(SimulatorRevision::BoundedMenuV1),
            simulator_revision_segments: None,
            lazy_priority_seats: None,
        },
    }
}

fn sample_message(game_id: GameId, message_id: u64, seat: usize, at: DateTime<Utc>) -> GameMessage {
    GameMessage {
        message_id: MessageId::from_raw(message_id),
        game_id,
        seat: SeatId::from_index(seat),
        player_name: format!("player {seat}"),
        text: format!("message {message_id}"),
        round: 1,
        turn: message_id as u32,
        phase: if message_id % 2 == 0 {
            None
        } else {
            Some("main_1".to_owned())
        },
        created_at: at,
    }
}

fn sample_thought(game_id: GameId, seat: usize, thought_id: u64, text: &str, at: DateTime<Utc>) -> Thought {
    Thought {
        thought_id: ThoughtId::from_raw(thought_id),
        game_id,
        seat: SeatId::from_index(seat),
        text: text.to_owned(),
        created_at: at,
    }
}

async fn run_game_store_contract(store: &dyn GameStore) {
    let first = game_id(1);
    let second = game_id(2);
    let third = game_id(3);
    let t0 = timestamp(1_700_000_000, 100);
    let t1 = timestamp(1_700_000_100, 200);

    let record_one = sample_record(first, t0, "one", None);
    let record_two = sample_record(
        second,
        t1,
        "two",
        Some(GameTerminal::Finished {
            outcome: GameOutcome::Winner {
                seat: SeatId::from_index(0),
                reason: "decked".to_owned(),
            },
        }),
    );
    let record_three = sample_record(
        third,
        t1,
        "three",
        Some(GameTerminal::Aborted {
            error: "time".to_owned(),
        }),
    );

    for record in [&record_one, &record_two, &record_three] {
        store.save_game(record).await.unwrap();
    }

    assert_eq!(store.game_record(first).await.unwrap(), Some(record_one.clone()));
    assert_eq!(store.game_record(game_id(99)).await.unwrap(), None);

    let page = store.games_page(ListGamesRequest::new(0, 2).unwrap()).await.unwrap();
    assert_eq!(page.total, 3);
    assert_eq!(page.next_offset, Some(2));
    assert_eq!(
        page.games.iter().map(|metadata| metadata.game_id).collect::<Vec<_>>(),
        vec![second, third]
    );

    let last = store.games_page(ListGamesRequest::new(2, 2).unwrap()).await.unwrap();
    assert_eq!(last.total, 3);
    assert_eq!(last.next_offset, None);
    assert_eq!(
        last.games.iter().map(|metadata| metadata.game_id).collect::<Vec<_>>(),
        vec![first]
    );

    assert_eq!(
        store.games_page(ListGamesRequest { offset: 0, limit: 0 }).await.unwrap_err(),
        CoreError::InvalidPagination(PaginationError::ZeroLimit)
    );

    let at = timestamp(1_700_000_200, 300);
    store
        .append_game_action(&CommittedGameAction {
            game_id: first,
            action_id: GameActionId::new(),
            seat: SeatId::from_index(0),
            payload: GameActionPayload::Priority { action_index: 2 },
            committed_at: at,
            simulator_revision: Some(agent_knights_core::SimulatorRevision::LegacyV1),
            priority_prompt_policy: Some(agent_knights_core::PriorityPromptPolicy::Legacy),
        })
        .await
        .unwrap();
    store
        .append_game_action(&CommittedGameAction {
            game_id: first,
            action_id: GameActionId::new(),
            seat: SeatId::from_index(1),
            payload: GameActionPayload::ManaPayment(ManaPaymentInput {
                action: ManaPaymentAction::Activate,
                source: Some(GameObjectId::from_raw(5)),
                ability_index: Some(1),
            }),
            committed_at: at,
            simulator_revision: None,
            priority_prompt_policy: None,
        })
        .await
        .unwrap();

    let actions = store.game_actions(first).await.unwrap();
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0].seat, SeatId::from_index(0));
    assert_eq!(actions[0].payload, GameActionPayload::Priority { action_index: 2 });
    assert_eq!(actions[0].simulator_revision, Some(SimulatorRevision::LegacyV1));
    assert_eq!(actions[0].priority_prompt_policy, Some(PriorityPromptPolicy::Legacy));
    assert_eq!(actions[1].seat, SeatId::from_index(1));
    assert_eq!(actions[1].simulator_revision, None);
    assert_eq!(actions[1].priority_prompt_policy, None);
    assert!(store.game_actions(second).await.unwrap().is_empty());

    let mut updated_metadata = record_one.metadata.clone();
    updated_metadata.terminal = Some(GameTerminal::Finished {
        outcome: GameOutcome::Winner {
            seat: SeatId::from_index(0),
            reason: "saved".to_owned(),
        },
    });
    store.update_game_metadata(&updated_metadata).await.unwrap();
    let updated_record = store.game_record(first).await.unwrap().unwrap();
    assert_eq!(updated_record.metadata, updated_metadata);
    assert_eq!(updated_record.setup, record_one.setup);

    let mut updated = updated_record;
    updated.metadata.terminal = Some(GameTerminal::Aborted {
        error: "saved again".to_owned(),
    });
    store.save_game(&updated).await.unwrap();
    assert_eq!(store.game_record(first).await.unwrap(), Some(updated));
}

async fn run_timeline_contract(timeline: &dyn GameTimeline) {
    let game_a = game_id(101);
    let game_b = game_id(102);
    let seat_one = SeatId::from_index(0);
    let seat_two = SeatId::from_index(1);
    let now = timestamp(1_700_001_000, 123_456_789);

    let thought_one = thought_payload(11, seat_one, "thought one", now);
    let thought_two = thought_payload(12, seat_one, "thought two", now);
    let thought_three = thought_payload(13, seat_two, "thought three", now);

    let mut expected = Vec::new();
    for (visibility, payload) in [
        (EventVisibility::Public, game_payload("public event")),
        (EventVisibility::Seat(seat_one), game_payload("seat one event")),
        (EventVisibility::Seat(seat_two), game_payload("seat two event")),
        (EventVisibility::FullOnly, game_payload("full only event")),
    ] {
        let event = NewHistoryEvent::new(now, visibility.clone(), payload.clone());
        let stored = timeline.append(game_a, event).await.unwrap();
        assert_eq!(stored.seq.raw(), expected.len() as u64 + 1);
        assert_eq!(stored.occurred_at, now);
        assert_eq!(stored.visibility, visibility);
        assert_eq!(stored.payload, payload);
        expected.push(stored);
    }

    for (seat, payload) in [
        (seat_one, thought_one.clone()),
        (seat_one, thought_two.clone()),
        (seat_two, thought_three.clone()),
    ] {
        let stored = timeline
            .append(game_a, NewHistoryEvent::at_seat(now, seat, payload.clone()))
            .await
            .unwrap();
        assert_eq!(stored.seq.raw(), expected.len() as u64 + 1);
        assert_eq!(stored.visibility, EventVisibility::Seat(seat));
        assert_eq!(stored.payload, payload);
        expected.push(stored);
    }

    let game_b_event = timeline
        .append(game_b, NewHistoryEvent::public(now, game_payload("other game")))
        .await
        .unwrap();
    assert_eq!(game_b_event.seq.raw(), 1);

    let request = HistoryPageRequest { offset: 0, limit: 10 };
    let public = timeline
        .history_page(game_a, &request, ViewerRole::Public, None)
        .await
        .unwrap();
    assert_eq!(public.total, 1);
    assert_eq!(public.events[0].seq.raw(), 1);

    let seat_one_page = timeline
        .history_page(game_a, &request, ViewerRole::Seat, Some(seat_one))
        .await
        .unwrap();
    assert_eq!(seat_one_page.total, 4);
    assert_eq!(
        seat_one_page.events.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(),
        vec![1, 2, 5, 6]
    );
    assert_eq!(seat_one_page.events[2].payload, thought_one);

    let seat_two_page = timeline
        .history_page(game_a, &request, ViewerRole::Seat, Some(seat_two))
        .await
        .unwrap();
    assert_eq!(seat_two_page.total, 3);
    assert_eq!(
        seat_two_page.events.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(),
        vec![1, 3, 7]
    );

    for role in [ViewerRole::Spectator, ViewerRole::Admin] {
        let full = timeline.history_page(game_a, &request, role, None).await.unwrap();
        assert_eq!(full.total, 7);
        assert_eq!(
            full.events.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(),
            (1..=7).collect::<Vec<_>>()
        );
        assert_eq!(full.events[4].payload, thought_one);
    }

    let page = timeline
        .history_page(
            game_a,
            &HistoryPageRequest { offset: 1, limit: 2 },
            ViewerRole::Seat,
            Some(seat_one),
        )
        .await
        .unwrap();
    assert_eq!(page.total, 4);
    assert_eq!(
        page.events.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(),
        vec![2, 5]
    );
    assert_eq!(page.next_offset, Some(3));

    let last = timeline
        .history_page(game_a, &HistoryPageRequest { offset: 5, limit: 2 }, ViewerRole::Admin, None)
        .await
        .unwrap();
    assert_eq!(last.total, 7);
    assert_eq!(
        last.events.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(),
        vec![6, 7]
    );
    assert_eq!(last.next_offset, None);

    let scope_one = SeatScope::new(game_a, seat_one);
    let first_thought = timeline
        .thoughts_page(scope_one, &ThoughtPageRequest::first(1).unwrap())
        .await
        .unwrap();
    assert_eq!(first_thought.thoughts.len(), 1);
    assert_eq!(first_thought.thoughts[0].text, "thought one");
    assert_eq!(first_thought.next.map(|id| id.raw()), Some(11));

    let rest = timeline
        .thoughts_page(scope_one, &ThoughtPageRequest::new(first_thought.next, 5).unwrap())
        .await
        .unwrap();
    assert_eq!(rest.thoughts.len(), 1);
    assert_eq!(rest.thoughts[0].text, "thought two");
    assert_eq!(rest.next, None);

    let scope_two = SeatScope::new(game_a, seat_two);
    let seat_two_thoughts = timeline
        .thoughts_page(scope_two, &ThoughtPageRequest::first(5).unwrap())
        .await
        .unwrap();
    assert_eq!(seat_two_thoughts.thoughts.len(), 1);
    assert_eq!(seat_two_thoughts.thoughts[0].text, "thought three");
    assert_eq!(
        timeline.latest_thought_id(scope_one).await.unwrap(),
        Some(ThoughtId::from_raw(12))
    );
    assert_eq!(
        timeline.latest_thought_id(scope_two).await.unwrap(),
        Some(ThoughtId::from_raw(13))
    );
    assert_eq!(
        timeline.latest_thought_id(SeatScope::new(game_b, seat_one)).await.unwrap(),
        None
    );
    let latest = timeline.latest_thoughts(scope_one, 1).await.unwrap();
    assert_eq!(latest.len(), 1);
    assert_eq!(latest[0].thought_id, ThoughtId::from_raw(12));
    assert_eq!(latest[0].text, "thought two");
    assert_eq!(
        timeline
            .latest_thoughts(scope_one, 5)
            .await
            .unwrap()
            .iter()
            .map(|thought| thought.text.as_str())
            .collect::<Vec<_>>(),
        vec!["thought one", "thought two"]
    );

    assert_eq!(
        timeline
            .thoughts_page(scope_one, &ThoughtPageRequest { after: None, limit: 0 })
            .await
            .unwrap_err(),
        CoreError::InvalidPagination(PaginationError::ZeroLimit)
    );
    assert_eq!(
        timeline
            .history_page(game_a, &HistoryPageRequest { offset: 0, limit: 0 }, ViewerRole::Public, None,)
            .await
            .unwrap_err(),
        CoreError::InvalidPagination(PaginationError::ZeroLimit)
    );

    let game_c = game_id(103);
    let t0 = timestamp(1_700_001_500, 0);
    let t1 = timestamp(1_700_001_501, 0);
    let t2 = timestamp(1_700_001_502, 0);
    for (at, summary) in [(t0, "one"), (t1, "two"), (t2, "three")] {
        timeline
            .append(game_c, NewHistoryEvent::public(at, game_payload(summary)))
            .await
            .unwrap();
    }
    let removed = timeline.remove_events_after(game_c, t1).await.unwrap();
    assert_eq!(removed, 1);
    let replayed = timeline
        .append(game_c, NewHistoryEvent::public(t1, game_payload("replacement")))
        .await
        .unwrap();
    assert_eq!(replayed.seq.raw(), 4);

    let game_d = game_id(104);
    let batch = timeline
        .append_many(
            game_d,
            vec![
                NewHistoryEvent::public(t0, game_payload("batch one")),
                NewHistoryEvent::public(t1, game_payload("batch two")),
            ],
        )
        .await
        .unwrap();
    assert_eq!(batch.iter().map(|event| event.seq.raw()).collect::<Vec<_>>(), vec![1, 2]);
}

async fn run_message_store_contract(store: &dyn MessageStore) {
    let game = game_id(201);
    let other_game = game_id(202);
    let now = timestamp(1_700_002_000, 42);
    let messages: Vec<GameMessage> = (1..=4)
        .map(|index| sample_message(game, index, (index % 2) as usize, now + Duration::seconds(index as i64)))
        .collect();
    for message in &messages {
        store.append_message(message).await.unwrap();
    }
    store.append_message(&sample_message(other_game, 1, 0, now)).await.unwrap();

    assert_eq!(store.messages_for_game(game).await.unwrap(), messages);
    assert_eq!(store.messages_for_game(other_game).await.unwrap().len(), 1);

    let first = store.message_page(game, MessagePageRequest::first(2).unwrap()).await.unwrap();
    assert_eq!(first.messages, messages[..2]);
    assert_eq!(first.next.map(|id| id.raw()), Some(2));
    assert_eq!(first.round, None);

    let second = store
        .message_page(game, MessagePageRequest::new(first.next, 2).unwrap())
        .await
        .unwrap();
    assert_eq!(second.messages, messages[2..]);
    assert_eq!(second.next, None);

    let after_last = store
        .message_page(game, MessagePageRequest::new(Some(MessageId::from_raw(4)), 2).unwrap())
        .await
        .unwrap();
    assert!(after_last.messages.is_empty());
    assert_eq!(after_last.next, None);

    let latest = store
        .message_page(game, MessagePageRequest::latest(2).unwrap())
        .await
        .unwrap();
    assert_eq!(latest.messages, messages[2..]);
    assert_eq!(latest.next, None);
    assert_eq!(latest.round, None);

    let latest_all = store
        .message_page(game, MessagePageRequest::latest(10).unwrap())
        .await
        .unwrap();
    assert_eq!(latest_all.messages, messages);
    assert_eq!(latest_all.next, None);

    let other = store
        .message_page(other_game, MessagePageRequest::first(10).unwrap())
        .await
        .unwrap();
    assert_eq!(other.messages.len(), 1);

    assert_eq!(
        store
            .message_page(game, MessagePageRequest::After { after: None, limit: 0 })
            .await
            .unwrap_err(),
        CoreError::InvalidPagination(PaginationError::ZeroLimit)
    );
    assert_eq!(
        store
            .message_page(game, MessagePageRequest::Latest { limit: 0 })
            .await
            .unwrap_err(),
        CoreError::InvalidPagination(PaginationError::ZeroLimit)
    );
}

async fn run_thought_store_contract(store: &dyn ThoughtStore) {
    let game = game_id(301);
    let other_game = game_id(302);
    let now = timestamp(1_700_003_000, 99);
    let first = sample_thought(game, 0, 1, "first", now);
    let second = sample_thought(game, 0, 2, "second", now + Duration::seconds(1));
    let other_seat = sample_thought(game, 1, 1, "other seat", now);
    let other_game_thought = sample_thought(other_game, 0, 1, "other game", now);
    for thought in [&first, &second, &other_seat, &other_game_thought] {
        store.append_thought(thought).await.unwrap();
    }

    let scope = SeatScope::new(game, SeatId::from_index(0));
    let first_page = store
        .thought_page(scope, ThoughtPageRequest::first(1).unwrap())
        .await
        .unwrap();
    assert_eq!(first_page.thoughts, vec![first.clone()]);
    assert_eq!(first_page.next.map(|id| id.raw()), Some(1));

    let second_page = store
        .thought_page(scope, ThoughtPageRequest::new(first_page.next, 5).unwrap())
        .await
        .unwrap();
    assert_eq!(second_page.thoughts, vec![second]);
    assert_eq!(second_page.next, None);

    let other_scope = SeatScope::new(game, SeatId::from_index(1));
    let other_page = store
        .thought_page(other_scope, ThoughtPageRequest::first(5).unwrap())
        .await
        .unwrap();
    assert_eq!(other_page.thoughts, vec![other_seat]);

    let other_game_scope = SeatScope::new(other_game, SeatId::from_index(0));
    let other_game_page = store
        .thought_page(other_game_scope, ThoughtPageRequest::first(5).unwrap())
        .await
        .unwrap();
    assert_eq!(other_game_page.thoughts, vec![other_game_thought]);

    assert_eq!(
        store
            .thought_page(scope, ThoughtPageRequest { after: None, limit: 0 })
            .await
            .unwrap_err(),
        CoreError::InvalidPagination(PaginationError::ZeroLimit)
    );
}

async fn run_all_contracts(store: &MemoryStore) {
    run_game_store_contract(store).await;
    run_timeline_contract(store).await;
    run_message_store_contract(store).await;
    run_thought_store_contract(store).await;
    assert_record_thought_writes_both_tables(store).await;
}

async fn run_all_sqlite_contracts(store: &SqliteStore) {
    run_game_store_contract(store).await;
    run_timeline_contract(store).await;
    run_message_store_contract(store).await;
    run_thought_store_contract(store).await;
    assert_record_thought_writes_both_tables(store).await;
}

async fn run_all_postgres_contracts(store: &PostgresStore) {
    run_game_store_contract(store).await;
    run_timeline_contract(store).await;
    run_message_store_contract(store).await;
    run_thought_store_contract(store).await;
    assert_record_thought_writes_both_tables(store).await;
}

async fn assert_record_thought_writes_both_tables<S: GameTimeline + ThoughtStore>(store: &S) {
    let game = game_id(801);
    let seat = SeatId::from_index(0);
    let created_at = timestamp(1_700_008_000, 0);
    let thought = sample_thought(game, 0, 1, "atomic note", created_at);
    assert_eq!(store.record_thought(&thought).await.unwrap(), ThoughtRecordOutcome::Recorded);
    let scope = SeatScope::new(game, seat);
    assert_eq!(
        store
            .thought_page(scope, ThoughtPageRequest::first(10).unwrap())
            .await
            .unwrap()
            .thoughts,
        vec![thought.clone()]
    );
    assert_eq!(
        store
            .thoughts_page(scope, &ThoughtPageRequest::first(10).unwrap())
            .await
            .unwrap()
            .thoughts,
        vec![thought.clone()]
    );
    assert_eq!(store.latest_thought_id(scope).await.unwrap(), Some(thought.thought_id));
}

async fn assert_remove_events_after_cleans_timeline_and_thought_table<S: GameTimeline + ThoughtStore>(store: &S) {
    let game = game_id(701);
    let seat = SeatId::from_index(0);
    let base = timestamp(1_700_006_000, 0);
    let created_at = base + Duration::seconds(1);
    let thought = sample_thought(game, 0, 1, "post-abort note", created_at);
    store.append_thought(&thought).await.unwrap();
    store
        .append(
            game,
            NewHistoryEvent::at_seat(created_at, seat, thought_payload(1, seat, "post-abort note", created_at)),
        )
        .await
        .unwrap();

    let removed = store.remove_events_after(game, base).await.unwrap();
    assert_eq!(removed, 2);
    assert!(
        store
            .thought_page(SeatScope::new(game, seat), ThoughtPageRequest::first(10).unwrap())
            .await
            .unwrap()
            .thoughts
            .is_empty()
    );
    assert!(
        store
            .thoughts_page(SeatScope::new(game, seat), &ThoughtPageRequest::first(10).unwrap())
            .await
            .unwrap()
            .thoughts
            .is_empty()
    );
}

#[tokio::test]
async fn memory_store_passes_contracts() {
    let store = MemoryStore::new();
    run_all_contracts(&store).await;
    assert_remove_events_after_cleans_timeline_and_thought_table(&store).await;
}

#[tokio::test]
async fn sqlite_in_memory_store_passes_contracts() {
    let store = SqliteStore::open_in_memory().unwrap();
    run_all_sqlite_contracts(&store).await;
    assert_remove_events_after_cleans_timeline_and_thought_table(&store).await;
}

fn temp_db_path(tag: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("agent-knights-store-{tag}-{}-{nanos}.sqlite", std::process::id()))
}

fn cleanup_db(path: &Path) {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut os = path.as_os_str().to_owned();
        os.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(os));
    }
}

#[tokio::test]
async fn sqlite_file_persists_across_reopen_and_migrates_once() {
    let path = temp_db_path("persist");
    let game = game_id(401);
    let seat = SeatId::from_index(0);
    let now = timestamp(1_700_004_000, 777);
    let record = sample_record(game, now, "persisted", None);
    let message = sample_message(game, 1, 0, now);
    let thought = sample_thought(game, 0, 1, "persisted thought", now);
    let event = HistoryEvent {
        seq: agent_knights_core::TimelineSeq::from_raw(1),
        occurred_at: now,
        visibility: EventVisibility::Public,
        payload: game_payload("persisted event"),
    };

    let expected_event = {
        let store = SqliteStore::open(&path).unwrap();
        store.save_game(&record).await.unwrap();
        store.append_message(&message).await.unwrap();
        store.append_thought(&thought).await.unwrap();
        store
            .append(game, NewHistoryEvent::public(now, event.payload.clone()))
            .await
            .unwrap()
    };
    assert_eq!(expected_event, event);

    let reopened = SqliteStore::open(&path).unwrap();
    assert_eq!(reopened.game_record(game).await.unwrap(), Some(record));
    let history = reopened
        .history_page(game, &HistoryPageRequest { offset: 0, limit: 10 }, ViewerRole::Public, None)
        .await
        .unwrap();
    assert_eq!(history.events, vec![event]);
    assert_eq!(
        reopened
            .message_page(game, MessagePageRequest::first(10).unwrap())
            .await
            .unwrap()
            .messages,
        vec![message]
    );
    assert_eq!(
        reopened
            .thought_page(SeatScope::new(game, seat), ThoughtPageRequest::first(10).unwrap())
            .await
            .unwrap()
            .thoughts,
        vec![thought]
    );

    let raw = Connection::open(&path).unwrap();
    let version: u32 = raw.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
    assert_eq!(version, 5);
    drop(raw);
    drop(reopened);
    cleanup_db(&path);
}

#[tokio::test]
async fn sqlite_store_failures_are_typed_and_do_not_corrupt_other_tables() {
    let path = temp_db_path("failure");
    let game = game_id(501);
    let now = timestamp(1_700_005_000, 5);
    let record = sample_record(game, now, "failure", None);
    let store = SqliteStore::open(&path).unwrap();
    store.save_game(&record).await.unwrap();

    let raw = Connection::open(&path).unwrap();
    raw.execute("DROP TABLE messages", []).unwrap();
    drop(raw);

    match store.append_message(&sample_message(game, 1, 0, now)).await {
        Err(CoreError::Storage(message)) => assert!(message.contains("append message"), "unexpected message: {message}"),
        Ok(()) => panic!("expected a storage error"),
        Err(other) => panic!("expected a storage error, got {other:?}"),
    }

    assert_eq!(store.game_record(game).await.unwrap(), Some(record));
    store
        .append(game, NewHistoryEvent::public(now, game_payload("still works")))
        .await
        .unwrap();

    drop(store);
    cleanup_db(&path);
}

async fn concurrent_append_sequences(timeline: Arc<dyn GameTimeline>, game: GameId) -> Vec<u64> {
    let thread_count = 16;
    let barrier = Arc::new(tokio::sync::Barrier::new(thread_count));
    let handles: Vec<_> = (0..thread_count)
        .map(|index| {
            let timeline = timeline.clone();
            let barrier = barrier.clone();
            tokio::spawn(async move {
                barrier.wait().await;
                timeline
                    .append(
                        game,
                        NewHistoryEvent::public(Utc::now(), game_payload(&format!("event {index}"))),
                    )
                    .await
                    .unwrap()
                    .seq
                    .raw()
            })
        })
        .collect();
    let mut seqs = Vec::with_capacity(handles.len());
    for handle in handles {
        seqs.push(handle.await.unwrap());
    }
    seqs
}

#[tokio::test]
async fn concurrent_timeline_appends_assign_unique_monotonic_sequences() {
    let expected: Vec<u64> = (1..=16).collect();

    let memory = Arc::new(MemoryStore::new());
    let memory_game = game_id(601);
    let memory_timeline: Arc<dyn GameTimeline> = memory.clone();
    let mut memory_seqs = concurrent_append_sequences(memory_timeline, memory_game).await;
    memory_seqs.sort_unstable();
    assert_eq!(memory_seqs, expected);
    let memory_history = memory
        .history_page(
            memory_game,
            &HistoryPageRequest { offset: 0, limit: 100 },
            ViewerRole::Public,
            None,
        )
        .await
        .unwrap();
    assert_eq!(memory_history.total, 16);

    let sqlite = Arc::new(SqliteStore::open_in_memory().unwrap());
    let sqlite_game = game_id(602);
    let sqlite_timeline: Arc<dyn GameTimeline> = sqlite.clone();
    let mut sqlite_seqs = concurrent_append_sequences(sqlite_timeline, sqlite_game).await;
    sqlite_seqs.sort_unstable();
    assert_eq!(sqlite_seqs, expected);
    let sqlite_history = sqlite
        .history_page(
            sqlite_game,
            &HistoryPageRequest { offset: 0, limit: 100 },
            ViewerRole::Public,
            None,
        )
        .await
        .unwrap();
    assert_eq!(sqlite_history.total, 16);
}

fn postgres_test_url() -> Option<String> {
    std::env::var("AGENT_KNIGHTS_TEST_DATABASE_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
}

#[tokio::test]
async fn postgres_store_passes_contracts_when_configured() {
    let Some(url) = postgres_test_url() else {
        eprintln!("skipping Postgres contract test; set AGENT_KNIGHTS_TEST_DATABASE_URL to run it");
        return;
    };
    let store = PostgresStore::connect(&url).await.unwrap();
    let admin = sqlx::PgPool::connect(&url).await.unwrap();
    sqlx::raw_sql("TRUNCATE games, game_actions, timeline_events, timeline_sequences, messages, thoughts")
        .execute(&admin)
        .await
        .unwrap();
    drop(admin);
    run_all_postgres_contracts(&store).await;
}

#[tokio::test]
async fn postgres_store_migrations_are_idempotent_and_data_persists_across_reconnect() {
    let Some(url) = postgres_test_url() else {
        eprintln!("skipping Postgres reconnect test; set AGENT_KNIGHTS_TEST_DATABASE_URL to run it");
        return;
    };
    let game = game_id(9_901);
    let now = timestamp(1_700_009_000, 42);
    let record = sample_record(game, now, "postgres persisted", None);
    {
        let store = PostgresStore::connect(&url).await.unwrap();
        store.save_game(&record).await.unwrap();
        store
            .append(game, NewHistoryEvent::public(now, game_payload("postgres event")))
            .await
            .unwrap();
    }
    let reopened = PostgresStore::connect(&url).await.unwrap();
    assert_eq!(reopened.game_record(game).await.unwrap(), Some(record));
    let history = reopened
        .history_page(game, &HistoryPageRequest { offset: 0, limit: 10 }, ViewerRole::Public, None)
        .await
        .unwrap();
    assert!(history.events.iter().any(|event| event.seq.raw() >= 1));
}

#[tokio::test]
async fn message_audio_cache_round_trips_in_memory_and_sqlite() {
    use agent_knights_core::{CachedMessageAudio, MessageAudioStore};

    let audio = CachedMessageAudio {
        cache_key: "audio-key-1".to_owned(),
        content_type: "audio/mpeg".to_owned(),
        bytes: vec![1, 2, 3, 4],
        created_at: timestamp(1_700_000_000, 0),
    };
    let memory = MemoryStore::new();
    assert_eq!(memory.message_audio("audio-key-1").await.unwrap(), None);
    memory.store_message_audio(&audio).await.unwrap();
    assert_eq!(memory.message_audio("audio-key-1").await.unwrap(), Some(audio.clone()));

    let store = SqliteStore::open_in_memory().unwrap();
    assert_eq!(store.message_audio("audio-key-1").await.unwrap(), None);
    store.store_message_audio(&audio).await.unwrap();
    assert_eq!(store.message_audio("audio-key-1").await.unwrap(), Some(audio.clone()));
    let mut replacement = audio.clone();
    replacement.bytes = vec![9];
    replacement.created_at = timestamp(1_700_000_100, 0);
    store.store_message_audio(&replacement).await.unwrap();
    assert_eq!(
        store.message_audio("audio-key-1").await.unwrap(),
        Some(replacement),
        "storing the same key again replaces the expired clip"
    );
}

#[tokio::test]
async fn postgres_concurrent_timeline_appends_assign_unique_monotonic_sequences() {
    let Some(url) = postgres_test_url() else {
        eprintln!("skipping Postgres concurrency test; set AGENT_KNIGHTS_TEST_DATABASE_URL to run it");
        return;
    };
    let store = PostgresStore::connect(&url).await.unwrap();
    let game = game_id(9_902);
    let admin = sqlx::PgPool::connect(&url).await.unwrap();
    sqlx::query("DELETE FROM timeline_events WHERE game_id = $1")
        .bind(game.to_string())
        .execute(&admin)
        .await
        .unwrap();
    sqlx::query("DELETE FROM timeline_sequences WHERE game_id = $1")
        .bind(game.to_string())
        .execute(&admin)
        .await
        .unwrap();
    drop(admin);
    let store = Arc::new(store);
    let timeline: Arc<dyn GameTimeline> = store.clone();
    let mut seqs = concurrent_append_sequences(timeline, game).await;
    seqs.sort_unstable();
    assert_eq!(seqs, (1..=16).collect::<Vec<_>>());
}
