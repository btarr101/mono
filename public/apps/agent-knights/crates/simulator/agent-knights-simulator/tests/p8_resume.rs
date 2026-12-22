use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration as StdDuration, Instant, SystemTime, UNIX_EPOCH},
};

use agent_knights_core::{
    CommittedGameAction, CoreError, GameActionChoices, GameActionId, GameActionPayload, GameMetadata, GameOutcome, GameRecord,
    GameSetup, GameStatus, GameStore, GameTimeline, HistoryPageRequest, HistoryPayload, NewHistoryEvent, PendingGameAction,
    PriorityActionView, SeatId, SeatMetadata, SeatScope, Thought, ThoughtId, ThoughtPageRequest, ThoughtRecorded, ThoughtStore,
    TokenConfig, UpdateCursor, UpdateEvent, ViewerRole,
};
use agent_knights_game::{CreatedGame, GameError, ResumePhase, ResumeState};
use agent_knights_mtg::{EngineOutcome, EnginePlayer, EngineSnapshot, FakeEngineDriver, FakeEngineStep, RawGameEvent};
use agent_knights_simulator::{Simulator, SimulatorConfig, StoreConfig};
use agent_knights_store::SqliteStore;
use chrono::Duration;

const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";

fn fixture_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared/agent-knights-mtg/tests/fixtures/cards_small.json")
}

fn temp_db_path(label: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("agent-knights-resume-{label}-{}-{nanos}.sqlite", std::process::id()))
}

fn cleanup_db(path: &Path) {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut os = path.as_os_str().to_owned();
        os.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(os));
    }
}

fn config(path: &Path) -> SimulatorConfig {
    SimulatorConfig::new(fixture_path())
        .with_token_config(TokenConfig::new(
            "agent-knights",
            b"resume-secret".to_vec(),
            Duration::seconds(3600),
        ))
        .with_store(StoreConfig::Sqlite(path.to_path_buf()))
        .with_default_max_turns(5)
        .with_default_message_timeout(Duration::seconds(30))
}

fn setup() -> GameSetup {
    GameSetup {
        decks: vec![DECK.to_owned(), DECK.to_owned()],
        deck_names: None,
        player_names: Some(vec!["Alice".to_owned(), "Bob".to_owned()]),
        base_seed: Some(7),
        max_turns: Some(2),
        message_timeout: None,
        action_timeout: None,
        greetings: None,
        silent_seats: None,
        table_talk: None,
        priority_prompt_policy: None,
        simulator_revision: None,
        deck_sources: None,
        simulator_revision_segments: None,
        lazy_priority_seats: None,
    }
}

fn priority_action(seat: SeatId) -> PendingGameAction {
    PendingGameAction::new(
        GameActionId::new(),
        seat,
        GameActionChoices::Priority {
            actions: vec![PriorityActionView {
                index: 0,
                kind: "pass_priority".to_owned(),
                label: "Pass priority".to_owned(),
            }],
        },
    )
}

fn boolean_action(seat: SeatId) -> PendingGameAction {
    PendingGameAction::new(
        GameActionId::new(),
        seat,
        GameActionChoices::Boolean {
            description: "Accept?".to_owned(),
            can_accept: true,
            source: None,
            source_name: None,
        },
    )
}

fn number_action(seat: SeatId) -> PendingGameAction {
    PendingGameAction::new(
        GameActionId::new(),
        seat,
        GameActionChoices::Number {
            description: "Choose a number".to_owned(),
            min: 1,
            max: 3,
            is_x_value: false,
            source: None,
        },
    )
}

fn raw_event(kind: &str, actor: SeatId, summary: &str) -> RawGameEvent {
    RawGameEvent {
        turn: 1,
        kind: kind.to_owned(),
        actor: Some(actor),
        object: Some(summary.to_owned()),
        source: None,
        summary: summary.to_owned(),
        amount: None,
        life: None,
    }
}

fn snapshot_with_hands(seats: usize) -> EngineSnapshot {
    EngineSnapshot {
        round: 1,
        turn: 1,
        phase: "main1".to_owned(),
        step: None,
        active_seat: Some(SeatId::from_index(0)),
        priority_seat: Some(SeatId::from_index(0)),
        players: (0..seats)
            .map(|index| {
                let seat = SeatId::from_index(index);
                EnginePlayer {
                    public: agent_knights_core::PublicPlayerState {
                        seat,
                        player_name: format!("Player {}", index + 1),
                        eliminated: false,
                        life: 40,
                        hand_size: 1,
                        library_size: 1,
                        graveyard: Vec::new(),
                        exile: Vec::new(),
                        command_zone: Vec::new(),
                        poison_counters: 0,
                        commander_damage: Vec::new(),
                    },
                    hand: vec![agent_knights_core::GameObjectView {
                        object_id: agent_knights_core::GameObjectId::from_raw(index as u64 * 10 + 1),
                        name: format!("Seat {index} Secret"),
                        zone: agent_knights_core::ZoneKind::Hand,
                        owner: seat,
                        controller: seat,
                        tapped: false,
                        face_down: false,
                        is_commander: false,
                        mana_cost: None,
                        type_line: "Creature".to_owned(),
                        power: Some(2),
                        toughness: Some(2),
                        counters: Default::default(),
                        attached_to: None,
                        attachments: Vec::new(),
                        buffs: Vec::new(),
                        command_tax: 0,
                    }],
                    library: Vec::new(),
                }
            })
            .collect(),
        battlefield: Vec::new(),
        stack: Vec::new(),
        combat: None,
    }
}

fn resumed_steps() -> Vec<FakeEngineStep> {
    let snapshot = snapshot_with_hands(2);
    [
        FakeEngineStep::Events {
            events: vec![raw_event("Cast", SeatId::from_index(0), "Cast: Sol Ring")],
        },
        FakeEngineStep::Decision {
            action: boolean_action(SeatId::from_index(0)),
            snapshot: Some(snapshot.clone()),
        },
        FakeEngineStep::Events {
            events: vec![raw_event("Cast", SeatId::from_index(0), "Cast: Arcane Signet")],
        },
        FakeEngineStep::TurnCompleted {
            turn: 1,
            events: vec![raw_event("Draw", SeatId::from_index(0), "Draw: Seat 0 Top")],
        },
        FakeEngineStep::Decision {
            action: priority_action(SeatId::from_index(1)),
            snapshot: Some(snapshot.clone()),
        },
        FakeEngineStep::Decision {
            action: number_action(SeatId::from_index(0)),
            snapshot: Some(snapshot.clone()),
        },
        FakeEngineStep::Finish {
            outcome: EngineOutcome {
                outcome: Some(GameOutcome::Winner {
                    seat: SeatId::from_index(0),
                    reason: "test".to_owned(),
                }),
                error: None,
            },
            snapshot: Some(snapshot),
            events: vec![raw_event("Cast", SeatId::from_index(0), "Cast: Final")],
        },
    ]
    .to_vec()
}

async fn wait_for_pending(seat: &agent_knights_game::SeatHandle) -> PendingGameAction {
    let mut stream = seat.subscribe_updates(None).unwrap();
    loop {
        let batch = stream.next().await.expect("update stream closed");
        for event in batch.events {
            if let UpdateEvent::GameActionPending(action) = event {
                return action;
            }
        }
    }
}

async fn wait_for_resume(simulator: &Simulator, game_id: agent_knights_core::GameId) -> CreatedGame {
    let mut status = simulator.game_service().resume_game(game_id).await.unwrap();
    let deadline = Instant::now() + StdDuration::from_secs(5);
    loop {
        match status.state {
            ResumeState::Ready => return status.created.expect("ready resume returns a created game"),
            ResumeState::Failed => panic!("resume failed: {:?}", status.message),
            ResumeState::Resuming => {}
        }
        assert!(Instant::now() < deadline, "resume timed out: {status:?}");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
        status = simulator.game_service().resume_status(game_id).await.unwrap();
    }
}

async fn wait_for_resume_failure(simulator: &Simulator, game_id: agent_knights_core::GameId) -> String {
    let mut status = simulator.game_service().resume_game(game_id).await.unwrap();
    let deadline = Instant::now() + StdDuration::from_secs(5);
    loop {
        match status.state {
            ResumeState::Failed => return status.message.unwrap_or_default(),
            ResumeState::Ready => panic!("expected resume failure, got ready"),
            ResumeState::Resuming => {}
        }
        assert!(Instant::now() < deadline, "resume timed out: {status:?}");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
        status = simulator.game_service().resume_status(game_id).await.unwrap();
    }
}

async fn wait_for_terminal(game: &agent_knights_game::GameHandle) {
    let deadline = Instant::now() + StdDuration::from_secs(2);
    loop {
        let metadata = game.metadata().unwrap();
        if metadata.status.is_terminal() {
            return;
        }
        assert!(Instant::now() < deadline, "game did not reach a terminal state");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
}

fn summaries(history: &agent_knights_core::HistoryPage) -> Vec<String> {
    history
        .events
        .iter()
        .filter_map(|event| match &event.payload {
            agent_knights_core::HistoryPayload::Game(game) => Some(game.summary.clone()),
            agent_knights_core::HistoryPayload::ThoughtRecorded(_) => None,
        })
        .collect()
}

#[tokio::test]
async fn resume_restores_state_history_messages_thoughts_and_pending_action() {
    let path = temp_db_path("full");
    let driver = Arc::new(FakeEngineDriver::new(resumed_steps()));

    let first = Simulator::with_engine_driver(config(&path), driver.clone()).await.unwrap();
    let created = first.game_service().create_game(setup()).await.unwrap();
    let game_id = created.metadata.game_id;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();

    let pending0 = wait_for_pending(&seat0).await;
    seat0
        .submit_game_action(pending0.action_id, GameActionPayload::Boolean(true))
        .await
        .unwrap();
    wait_for_pending(&seat1).await;

    let journal = first.thought_service().journal(&created.seat_tokens[0]).unwrap();
    journal.record("first thought".to_owned()).await.unwrap();
    seat0.send_message("hello table".to_owned()).await.unwrap();

    let history_before = created
        .game
        .viewer(Some(created.spectator_token.as_token()))
        .unwrap()
        .history(Default::default())
        .await
        .unwrap();
    assert_eq!(
        summaries(&history_before),
        vec!["Cast: Sol Ring", "Cast: Arcane Signet", "Draw: Seat 0 Top"]
    );
    assert_eq!(history_before.total, 4, "three game events plus one thought");

    first.shutdown();
    drop(first);

    let second = Simulator::with_engine_driver(config(&path), driver.clone()).await.unwrap();
    assert!(matches!(
        second.game_service().game(game_id),
        Err(GameError::Core(CoreError::GameNotFound(_)))
    ));
    let persisted = second.game_service().game_metadata(game_id).await.unwrap();
    assert_eq!(persisted.status, GameStatus::Running);
    assert_eq!(persisted.pending_seat, Some(SeatId::from_index(1)));
    let listed = second.game_service().games(Default::default()).await.unwrap();
    assert_eq!(listed.total, 1);
    assert_eq!(listed.games[0].game_id, game_id);

    let resumed = wait_for_resume(&second, game_id).await;
    let resume_status = second.game_service().resume_status(game_id).await.unwrap();
    assert_eq!(resume_status.state, ResumeState::Ready);
    assert_eq!(resume_status.phase, ResumePhase::Ready);
    assert_eq!(resume_status.replayed_actions, 1);
    assert_eq!(resume_status.total_actions, 1);
    assert_eq!(resume_status.progress_percent, 100);
    assert_eq!(resumed.metadata.status, GameStatus::Running);
    assert_eq!(resumed.metadata.pending_seat, Some(SeatId::from_index(1)));
    assert_eq!(resumed.seat_tokens.len(), 2);

    let resumed_seat0 = resumed.game.seat(&created.seat_tokens[0]).unwrap();
    let resumed_seat1 = resumed.game.seat(&created.seat_tokens[1]).unwrap();
    let seat_state = resumed_seat1.state().unwrap();
    match seat_state {
        agent_knights_core::GameStateView::Seat(state) => {
            assert_eq!(state.hand.len(), 1);
            assert_eq!(state.hand[0].name, "Seat 1 Secret");
        }
        _ => panic!("expected seat state"),
    }

    let history_after = resumed
        .game
        .viewer(Some(created.spectator_token.as_token()))
        .unwrap()
        .history(Default::default())
        .await
        .unwrap();
    assert_eq!(history_after.total, history_before.total, "resume must not duplicate history");
    assert_eq!(summaries(&history_after), summaries(&history_before));
    let public_history = resumed.game.viewer(None).unwrap().history(Default::default()).await.unwrap();
    assert_eq!(
        summaries(&public_history),
        vec!["Cast: Sol Ring", "Cast: Arcane Signet"],
        "seat-scoped draw events and thoughts stay hidden from the public view"
    );

    let messages = resumed.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    assert_eq!(messages.messages.len(), 1);
    assert_eq!(messages.messages[0].text, "hello table");
    assert_eq!(messages.round, None, "in-flight message rounds are dropped on restart");

    let resumed_journal = second.thought_service().journal(&created.seat_tokens[0]).unwrap();
    let entries = resumed_journal.entries(ThoughtPageRequest::first(10).unwrap()).await.unwrap();
    assert_eq!(entries.thoughts.len(), 1);
    assert_eq!(entries.thoughts[0].text, "first thought");
    let next_thought = resumed_journal.record("second thought".to_owned()).await.unwrap();
    assert_eq!(next_thought.thought_id.raw(), 2, "thought ids continue after restart");

    let pending_actions = resumed_seat1.get_game_actions().unwrap();
    let agent_knights_core::GameActionsView::Pending(replayed_pending) = pending_actions else {
        panic!("expected replayed pending action");
    };
    let stale_id = GameActionId::new();
    assert!(matches!(
        resumed_seat1
            .submit_game_action(stale_id, GameActionPayload::Priority { action_index: 0 }).await,
        Err(GameError::Core(CoreError::StaleGameAction(id))) if id == stale_id
    ));

    let mut stale_stream = resumed_seat1.subscribe_updates(Some(UpdateCursor::from_raw(999))).unwrap();
    let bootstrap = stale_stream.next().await.expect("bootstrap batch");
    assert!(bootstrap.cursor.raw() > 999, "resumed cursors live in a fresh epoch");
    assert!(bootstrap.events.iter().any(|event| matches!(
        event,
        UpdateEvent::GameActionPending(action) if action.action_id == replayed_pending.action_id
    )));

    resumed_seat1
        .submit_game_action(replayed_pending.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();
    let pending2 = wait_for_pending(&resumed_seat0).await;
    resumed_seat0
        .submit_game_action(pending2.action_id, GameActionPayload::Number(2))
        .await
        .unwrap();
    wait_for_terminal(&resumed.game).await;
    let metadata = resumed.game.metadata().unwrap();
    assert_eq!(metadata.status, GameStatus::Finished);
    assert_eq!(
        metadata.outcome,
        Some(GameOutcome::Winner {
            seat: SeatId::from_index(0),
            reason: "test".to_owned(),
        })
    );
    let final_history = resumed
        .game
        .viewer(Some(created.spectator_token.as_token()))
        .unwrap()
        .history(Default::default())
        .await
        .unwrap();
    assert!(summaries(&final_history).contains(&"Cast: Final".to_owned()));

    second.shutdown();
    drop(second);
    cleanup_db(&path);
}

#[tokio::test]
async fn resume_live_game_reissues_tokens_without_replaying() {
    let path = temp_db_path("live");
    let driver = Arc::new(FakeEngineDriver::new(vec![FakeEngineStep::Decision {
        action: boolean_action(SeatId::from_index(0)),
        snapshot: Some(snapshot_with_hands(2)),
    }]));
    let simulator = Simulator::with_engine_driver(config(&path), driver).await.unwrap();
    let created = simulator.game_service().create_game(setup()).await.unwrap();
    let pending = wait_for_pending(&created.game.seat(&created.seat_tokens[0]).unwrap()).await;

    let status = simulator.game_service().resume_game(created.metadata.game_id).await.unwrap();
    assert_eq!(status.state, ResumeState::Ready);
    let resumed = status.created.expect("live resume returns a created game");
    assert_eq!(resumed.seat_tokens.len(), 2);
    let action = resumed
        .game
        .seat(&resumed.seat_tokens[0])
        .unwrap()
        .get_game_actions()
        .unwrap();
    match action {
        agent_knights_core::GameActionsView::Pending(action) => assert_eq!(action.action_id, pending.action_id),
        other => panic!("expected same live pending action, got {other:?}"),
    }

    simulator.shutdown();
    drop(simulator);
    cleanup_db(&path);
}

#[tokio::test]
async fn resume_rejects_finished_unknown_and_persists_replay_failures() {
    let path = temp_db_path("terminal");
    let finished_driver = Arc::new(FakeEngineDriver::new(vec![
        FakeEngineStep::Decision {
            action: boolean_action(SeatId::from_index(0)),
            snapshot: Some(snapshot_with_hands(2)),
        },
        FakeEngineStep::Finish {
            outcome: EngineOutcome {
                outcome: Some(GameOutcome::Winner {
                    seat: SeatId::from_index(0),
                    reason: "done".to_owned(),
                }),
                error: None,
            },
            snapshot: Some(snapshot_with_hands(2)),
            events: Vec::new(),
        },
    ]));
    let first = Simulator::with_engine_driver(config(&path), finished_driver).await.unwrap();
    let finished = first.game_service().create_game(setup()).await.unwrap();
    let pending = wait_for_pending(&finished.game.seat(&finished.seat_tokens[0]).unwrap()).await;
    finished
        .game
        .seat(&finished.seat_tokens[0])
        .unwrap()
        .submit_game_action(pending.action_id, GameActionPayload::Boolean(true))
        .await
        .unwrap();
    wait_for_terminal(&finished.game).await;
    first.shutdown();
    drop(first);

    let second = Simulator::with_engine_driver(
        config(&path),
        Arc::new(FakeEngineDriver::new(Vec::new())) as Arc<dyn agent_knights_mtg::EngineDriver>,
    )
    .await
    .unwrap();
    let finished_id = finished.metadata.game_id;
    assert!(matches!(
        second.game_service().resume_game(finished_id).await,
        Err(GameError::Core(CoreError::GameNotResumable(id))) if id == finished_id
    ));
    let metadata: GameMetadata = second.game_service().game_metadata(finished_id).await.unwrap();
    assert_eq!(metadata.status, GameStatus::Finished);
    let unknown = agent_knights_core::GameId::new();
    assert!(matches!(
        second.game_service().resume_game(unknown).await,
        Err(GameError::Core(CoreError::GameNotFound(id))) if id == unknown
    ));
    second.shutdown();
    drop(second);

    let divergent_driver = Arc::new(FakeEngineDriver::new(vec![
        FakeEngineStep::Decision {
            action: boolean_action(SeatId::from_index(0)),
            snapshot: Some(snapshot_with_hands(2)),
        },
        FakeEngineStep::Decision {
            action: priority_action(SeatId::from_index(1)),
            snapshot: Some(snapshot_with_hands(2)),
        },
        FakeEngineStep::Finish {
            outcome: EngineOutcome {
                outcome: None,
                error: Some("done".to_owned()),
            },
            snapshot: Some(snapshot_with_hands(2)),
            events: Vec::new(),
        },
    ]));
    let third = Simulator::with_engine_driver(config(&path), divergent_driver).await.unwrap();
    let broken = third.game_service().create_game(setup()).await.unwrap();
    let pending = wait_for_pending(&broken.game.seat(&broken.seat_tokens[0]).unwrap()).await;
    broken
        .game
        .seat(&broken.seat_tokens[0])
        .unwrap()
        .submit_game_action(pending.action_id, GameActionPayload::Boolean(true))
        .await
        .unwrap();
    let _ = wait_for_pending(&broken.game.seat(&broken.seat_tokens[1]).unwrap()).await;
    let broken_id = broken.metadata.game_id;
    third.shutdown();
    drop(third);

    let changed_driver = Arc::new(FakeEngineDriver::new(vec![
        FakeEngineStep::Decision {
            action: boolean_action(SeatId::from_index(1)),
            snapshot: Some(snapshot_with_hands(2)),
        },
        FakeEngineStep::Finish {
            outcome: EngineOutcome {
                outcome: None,
                error: Some("done".to_owned()),
            },
            snapshot: Some(snapshot_with_hands(2)),
            events: Vec::new(),
        },
    ]));
    let fourth = Simulator::with_engine_driver(config(&path), changed_driver).await.unwrap();
    let failure = wait_for_resume_failure(&fourth, broken_id).await;
    assert!(
        failure.contains("replay divergence"),
        "expected replay divergence, got {failure}"
    );
    let failed_status = fourth.game_service().resume_status(broken_id).await.unwrap();
    assert_eq!(failed_status.state, ResumeState::Failed);
    assert_eq!(failed_status.phase, ResumePhase::Failed);
    assert!(matches!(
        fourth.game_service().game(broken_id),
        Err(GameError::Core(CoreError::GameNotFound(_)))
    ));
    let persisted = fourth.game_service().game_metadata(broken_id).await.unwrap();
    assert_eq!(persisted.status, GameStatus::Aborted);
    assert!(
        persisted
            .error
            .as_deref()
            .is_some_and(|error| error.contains("replay divergence")),
        "expected persisted divergence error, got {:?}",
        persisted.error
    );
    let retried = fourth.game_service().resume_game(broken_id).await.unwrap();
    assert_eq!(retried.state, ResumeState::Failed);
    assert!(retried.message.is_some_and(|message| message.contains("replay divergence")));

    fourth.shutdown();
    drop(fourth);
    cleanup_db(&path);
}

#[tokio::test]
async fn resume_recovers_legacy_aborted_action_and_trims_post_abort_journal() {
    let path = temp_db_path("legacy-abort");
    let game_id = agent_knights_core::GameId::new();
    let seat = SeatId::from_index(0);
    let other = SeatId::from_index(1);
    let abort_time = chrono::Utc::now();
    let created_at = abort_time - Duration::seconds(60);
    let recorded_action = priority_action(seat);
    let payload = GameActionPayload::Priority { action_index: 0 };
    let metadata = GameMetadata {
        game_id,
        status: GameStatus::Aborted,
        round: 8,
        turn: 1,
        phase: "combat phase".to_owned(),
        step: Some("declare attackers step".to_owned()),
        active_seat: Some(seat),
        priority_seat: Some(seat),
        pending_seat: None,
        seats: vec![
            SeatMetadata {
                seat,
                player_name: "Alice".to_owned(),
                deck_name: "Hounds".to_owned(),
                commanders: vec!["Isamaru, Hound of Konda".to_owned()],
            },
            SeatMetadata {
                seat: other,
                player_name: "Bob".to_owned(),
                deck_name: "Hounds".to_owned(),
                commanders: vec!["Isamaru, Hound of Konda".to_owned()],
            },
        ],
        outcome: None,
        error: Some("engine error: Response error: Invalid attackers: bad declaration".to_owned()),
        created_at,
        updated_at: abort_time,
    };
    let store = SqliteStore::open(&path).unwrap();
    store
        .save_game(&GameRecord {
            metadata: metadata.clone(),
            setup: setup(),
        })
        .await
        .unwrap();
    store
        .append_game_action(&CommittedGameAction {
            game_id,
            action_id: recorded_action.action_id,
            seat,
            payload: payload.clone(),
            committed_at: abort_time - Duration::seconds(5),
            simulator_revision: None,
            priority_prompt_policy: None,
        })
        .await
        .unwrap();
    let after_abort = abort_time + Duration::seconds(1);
    store
        .append(
            game_id,
            NewHistoryEvent::public(
                after_abort,
                HistoryPayload::ThoughtRecorded(ThoughtRecorded {
                    thought_id: ThoughtId::from_raw(1),
                    seat,
                    text: "post-abort note".to_owned(),
                    created_at: after_abort,
                }),
            ),
        )
        .await
        .unwrap();
    store
        .append_thought(&Thought {
            thought_id: ThoughtId::from_raw(1),
            game_id,
            seat,
            text: "post-abort note".to_owned(),
            created_at: after_abort,
        })
        .await
        .unwrap();
    drop(store);

    let driver = Arc::new(FakeEngineDriver::new(vec![
        FakeEngineStep::Decision {
            action: recorded_action.clone(),
            snapshot: None,
        },
        FakeEngineStep::Decision {
            action: boolean_action(other),
            snapshot: Some(snapshot_with_hands(2)),
        },
        FakeEngineStep::Finish {
            outcome: EngineOutcome {
                outcome: None,
                error: Some("done".to_owned()),
            },
            snapshot: Some(snapshot_with_hands(2)),
            events: Vec::new(),
        },
    ]));
    let simulator = Simulator::with_engine_driver(config(&path), driver).await.unwrap();
    let resumed = wait_for_resume(&simulator, game_id).await;
    assert_eq!(resumed.metadata.status, GameStatus::Running);
    assert_eq!(resumed.metadata.error, None);
    simulator.shutdown();
    drop(simulator);

    let reopened = SqliteStore::open(&path).unwrap();
    assert!(
        reopened.game_actions(game_id).await.unwrap().is_empty(),
        "legacy recovery should remove the trailing rejected action"
    );
    let history = reopened
        .history_page(game_id, &HistoryPageRequest::default(), ViewerRole::Spectator, None)
        .await
        .unwrap();
    assert_eq!(history.total, 0, "post-abort history/thought entries should be removed");
    let thoughts = reopened
        .thought_page(SeatScope::new(game_id, seat), ThoughtPageRequest::first(10).unwrap())
        .await
        .unwrap();
    assert!(thoughts.thoughts.is_empty());
    let persisted = reopened.game_record(game_id).await.unwrap().unwrap();
    assert_eq!(persisted.metadata.status, GameStatus::Running);
    assert_eq!(persisted.metadata.error, None);
    cleanup_db(&path);
}
