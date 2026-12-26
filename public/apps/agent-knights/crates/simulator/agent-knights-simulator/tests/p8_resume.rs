mod common;

use std::{
    path::Path,
    sync::Arc,
    time::{Duration as StdDuration, Instant},
};

use agent_knights_core::{
    CommittedGameAction, CoreError, GameActionId, GameActionPayload, GameListPage, GameMessage, GameMetadata, GameOutcome,
    GameRecord, GameSetup, GameStatus, GameStore, GameTerminal, GameTimeline, HistoryEvent, HistoryPage, HistoryPageRequest,
    HistoryPayload, ListGamesRequest, MessagePage, MessagePageRequest, MessageStore, NarrationSettings, NewHistoryEvent, SeatId,
    SeatMetadata, SeatScope, Thought, ThoughtId, ThoughtPage, ThoughtPageRequest, ThoughtRecorded, ThoughtStore, TokenSigner,
    UpdateCursor, ViewerRole,
};
use agent_knights_game::{
    CreatedGame, GameError, GameService, GameServiceConfig, GameSettingsPatch, ResumePhase, ResumeState, Viewer,
};
use agent_knights_mtg::{CardCatalog, DeckImporter, EngineDriver, EngineOutcome, FakeEngineDriver, FakeEngineStep};
use agent_knights_simulator::{Simulator, SimulatorConfig, StoreConfig};
use agent_knights_store::SqliteStore;
use async_trait::async_trait;
use chrono::Duration;
use common::{
    DECK, boolean_action, cleanup_db, fixture_path, number_action, pending_action_in, priority_action, raw_event, setup,
    simulator_config, snapshot_with_hands, summaries, temp_db_path, token_config, wait_for_pending, wait_for_terminal,
};

fn config(path: &Path) -> SimulatorConfig {
    simulator_config(
        StoreConfig::Sqlite(path.to_path_buf()),
        "resume-secret",
        Duration::seconds(30),
    )
}

fn resume_setup() -> GameSetup {
    let mut setup = setup(vec![DECK.to_owned(), DECK.to_owned()]);
    setup.seats[0].player_name = Some("Alice".to_owned());
    setup.seats[1].player_name = Some("Bob".to_owned());
    setup.max_turns = Some(2);
    setup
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
            outcome: EngineOutcome::Finished {
                outcome: GameOutcome::Winner {
                    seat: SeatId::from_index(0),
                    reason: "test".to_owned(),
                },
            },
            snapshot: Some(snapshot),
            events: vec![raw_event("Cast", SeatId::from_index(0), "Cast: Final")],
        },
    ]
    .to_vec()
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

#[tokio::test]
async fn resume_restores_state_history_messages_thoughts_and_pending_action() {
    let path = temp_db_path("full");
    let driver = Arc::new(FakeEngineDriver::new(resumed_steps()));

    let first = Simulator::with_engine_driver(config(&path), driver.clone()).await.unwrap();
    let created = first.game_service().create_game(resume_setup()).await.unwrap();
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

    let admin = match created.game.viewer(Some(created.admin_token.as_token())).unwrap() {
        Viewer::Admin(admin) => admin,
        Viewer::Public(_) | Viewer::Seat(_) | Viewer::Spectator(_) => panic!("expected admin handle"),
    };
    admin
        .update_settings(GameSettingsPatch {
            message_timeout: Some(Duration::seconds(11)),
            action_timeout: Some(Duration::seconds(22)),
            tts: Some(NarrationSettings::Enabled {
                speed: Some(1.25),
                instructions: Some("calm".to_owned()),
            }),
            ..Default::default()
        })
        .await
        .unwrap();

    first.shutdown();
    drop(first);

    let second = Simulator::with_engine_driver(config(&path), driver.clone()).await.unwrap();
    match second.game_service().game(game_id) {
        Err(GameError::Core(CoreError::GameNotFound(id))) if id == game_id => {}
        Err(other) => panic!("expected game not found, got {other:?}"),
        Ok(_) => panic!("resumed game should not be published yet"),
    }
    let persisted = second.game_service().game_metadata(game_id).await.unwrap();
    assert_eq!(persisted.status(), GameStatus::Running);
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
    assert_eq!(resumed.metadata.status(), GameStatus::Running);
    assert_eq!(resumed.metadata.pending_seat, Some(SeatId::from_index(1)));
    assert_eq!(resumed.seat_tokens.len(), 2);
    let resumed_settings = resumed.game.runtime_settings();
    assert_eq!(resumed_settings.message_timeout, Duration::seconds(11));
    assert_eq!(resumed_settings.action_timeout, Duration::seconds(22));
    assert_eq!(
        resumed_settings.tts,
        NarrationSettings::Enabled {
            speed: Some(1.25),
            instructions: Some("calm".to_owned()),
        }
    );

    let resumed_seat0 = resumed.game.seat(&created.seat_tokens[0]).unwrap();
    let resumed_seat1 = resumed.game.seat(&created.seat_tokens[1]).unwrap();
    let seat_state = resumed_seat1.state();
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

    let pending_actions = resumed_seat1.get_game_actions();
    let agent_knights_core::GameActionsView::Pending(replayed_pending) = pending_actions else {
        panic!("expected replayed pending action");
    };
    let stale_id = GameActionId::new();
    match resumed_seat1
        .submit_game_action(stale_id, GameActionPayload::Priority { action_index: 0 })
        .await
    {
        Err(GameError::Core(CoreError::StaleGameAction(id))) if id == stale_id => {}
        Err(other) => panic!("expected stale action error, got {other:?}"),
        Ok(_) => panic!("stale action should have been rejected"),
    }

    let mut stale_stream = resumed_seat1.subscribe_updates(Some(UpdateCursor::from_raw(999))).unwrap();
    let bootstrap = stale_stream.next().await.expect("bootstrap batch");
    assert!(bootstrap.cursor.raw() > 999, "resumed cursors live in a fresh epoch");
    assert!(pending_action_in(&bootstrap.events).is_some_and(|action| action.action_id == replayed_pending.action_id));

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
    let metadata = resumed.game.metadata();
    assert_eq!(metadata.status(), GameStatus::Finished);
    assert_eq!(
        metadata.terminal.as_ref().and_then(GameTerminal::outcome),
        Some(&GameOutcome::Winner {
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
    let created = simulator.game_service().create_game(resume_setup()).await.unwrap();
    let pending = wait_for_pending(&created.game.seat(&created.seat_tokens[0]).unwrap()).await;

    let status = simulator.game_service().resume_game(created.metadata.game_id).await.unwrap();
    assert_eq!(status.state, ResumeState::Ready);
    let resumed = status.created.expect("live resume returns a created game");
    assert_eq!(resumed.seat_tokens.len(), 2);
    let action = resumed.game.seat(&resumed.seat_tokens[0]).unwrap().get_game_actions();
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
            outcome: EngineOutcome::Finished {
                outcome: GameOutcome::Winner {
                    seat: SeatId::from_index(0),
                    reason: "done".to_owned(),
                },
            },
            snapshot: Some(snapshot_with_hands(2)),
            events: Vec::new(),
        },
    ]));
    let first = Simulator::with_engine_driver(config(&path), finished_driver).await.unwrap();
    let finished = first.game_service().create_game(resume_setup()).await.unwrap();
    let pending = wait_for_pending(&finished.game.seat(&finished.seat_tokens[0]).unwrap()).await;
    finished
        .game
        .seat(&finished.seat_tokens[0])
        .unwrap()
        .submit_game_action(pending.action_id, GameActionPayload::Boolean(true))
        .await
        .unwrap();
    wait_for_terminal(&finished.game).await;
    let finished_id = finished.metadata.game_id;
    first.shutdown();
    drop(first);

    let second = Simulator::with_engine_driver(
        config(&path),
        Arc::new(FakeEngineDriver::new(Vec::new())) as Arc<dyn agent_knights_mtg::EngineDriver>,
    )
    .await
    .unwrap();
    let deadline = Instant::now() + StdDuration::from_secs(2);
    loop {
        let persisted = second.game_service().game_metadata(finished_id).await.unwrap();
        if persisted.status() == GameStatus::Finished {
            break;
        }
        assert!(Instant::now() < deadline, "terminal metadata was not persisted");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    match second.game_service().resume_game(finished_id).await {
        Err(GameError::Core(CoreError::GameNotResumable(id))) if id == finished_id => {}
        other => panic!("expected finished game to be non-resumable, got {other:?}"),
    }
    let metadata: GameMetadata = second.game_service().game_metadata(finished_id).await.unwrap();
    assert_eq!(metadata.status(), GameStatus::Finished);
    let unknown = agent_knights_core::GameId::new();
    match second.game_service().resume_game(unknown).await {
        Err(GameError::Core(CoreError::GameNotFound(id))) if id == unknown => {}
        other => panic!("expected unknown game to be not found, got {other:?}"),
    }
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
            outcome: EngineOutcome::Aborted {
                error: "done".to_owned(),
            },
            snapshot: Some(snapshot_with_hands(2)),
            events: Vec::new(),
        },
    ]));
    let third = Simulator::with_engine_driver(config(&path), divergent_driver).await.unwrap();
    let broken = third.game_service().create_game(resume_setup()).await.unwrap();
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
            outcome: EngineOutcome::Aborted {
                error: "done".to_owned(),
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
    match fourth.game_service().game(broken_id) {
        Err(GameError::Core(CoreError::GameNotFound(id))) if id == broken_id => {}
        Err(other) => panic!("expected game not found, got {other:?}"),
        Ok(_) => panic!("failed replay should not leave a live game"),
    }
    let persisted = fourth.game_service().game_metadata(broken_id).await.unwrap();
    assert_eq!(persisted.status(), GameStatus::Aborted);
    let error = persisted
        .terminal
        .as_ref()
        .and_then(GameTerminal::error)
        .expect("aborted metadata should carry an error");
    assert!(
        error.contains("replay divergence"),
        "expected persisted divergence error, got {error:?}"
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
        terminal: Some(GameTerminal::Aborted {
            error: "engine error: Response error: Invalid attackers: bad declaration".to_owned(),
        }),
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
        created_at,
        updated_at: abort_time,
    };
    let store = SqliteStore::open(&path).unwrap();
    store
        .save_game(&GameRecord {
            metadata: metadata.clone(),
            setup: resume_setup(),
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
            outcome: EngineOutcome::Aborted {
                error: "done".to_owned(),
            },
            snapshot: Some(snapshot_with_hands(2)),
            events: Vec::new(),
        },
    ]));
    let simulator = Simulator::with_engine_driver(config(&path), driver).await.unwrap();
    let resumed = wait_for_resume(&simulator, game_id).await;
    assert_eq!(resumed.metadata.status(), GameStatus::Running);
    assert_eq!(resumed.metadata.terminal, None);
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
    assert_eq!(persisted.metadata.status(), GameStatus::Running);
    assert_eq!(persisted.metadata.terminal, None);
    cleanup_db(&path);
}

struct GatedStore {
    inner: Arc<SqliteStore>,
    allow_metadata: tokio::sync::watch::Sender<bool>,
    metadata_update_started: Arc<tokio::sync::Notify>,
}

#[async_trait]
impl GameStore for GatedStore {
    async fn save_game(&self, record: &GameRecord) -> Result<(), CoreError> { self.inner.save_game(record).await }

    async fn update_game_metadata(&self, metadata: &GameMetadata) -> Result<(), CoreError> {
        self.metadata_update_started.notify_one();
        let mut receiver = self.allow_metadata.subscribe();
        while !*receiver.borrow() {
            if receiver.changed().await.is_err() {
                break;
            }
        }
        self.inner.update_game_metadata(metadata).await
    }

    async fn update_game_setup(&self, game_id: agent_knights_core::GameId, setup: &GameSetup) -> Result<(), CoreError> {
        self.inner.update_game_setup(game_id, setup).await
    }

    async fn append_game_action(&self, action: &CommittedGameAction) -> Result<(), CoreError> {
        self.inner.append_game_action(action).await
    }

    async fn game_actions(&self, game_id: agent_knights_core::GameId) -> Result<Vec<CommittedGameAction>, CoreError> {
        self.inner.game_actions(game_id).await
    }

    async fn remove_game_action(&self, game_id: agent_knights_core::GameId, action_id: GameActionId) -> Result<(), CoreError> {
        self.inner.remove_game_action(game_id, action_id).await
    }

    async fn game_record(&self, game_id: agent_knights_core::GameId) -> Result<Option<GameRecord>, CoreError> {
        self.inner.game_record(game_id).await
    }

    async fn games_page(&self, page: ListGamesRequest) -> Result<GameListPage, CoreError> { self.inner.games_page(page).await }
}

#[async_trait]
impl MessageStore for GatedStore {
    async fn append_message(&self, message: &GameMessage) -> Result<(), CoreError> { self.inner.append_message(message).await }

    async fn messages_for_game(&self, game_id: agent_knights_core::GameId) -> Result<Vec<GameMessage>, CoreError> {
        self.inner.messages_for_game(game_id).await
    }

    async fn message_page(
        &self,
        game_id: agent_knights_core::GameId,
        page: MessagePageRequest,
    ) -> Result<MessagePage, CoreError> {
        self.inner.message_page(game_id, page).await
    }
}

#[async_trait]
impl GameTimeline for GatedStore {
    async fn append(&self, game_id: agent_knights_core::GameId, event: NewHistoryEvent) -> Result<HistoryEvent, CoreError> {
        self.inner.append(game_id, event).await
    }

    async fn history_page(
        &self,
        game_id: agent_knights_core::GameId,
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
        self.inner.latest_thoughts(scope, limit).await
    }

    async fn latest_thought_id(&self, scope: SeatScope) -> Result<Option<ThoughtId>, CoreError> {
        self.inner.latest_thought_id(scope).await
    }

    async fn remove_events_after(
        &self,
        game_id: agent_knights_core::GameId,
        cutoff: chrono::DateTime<chrono::Utc>,
    ) -> Result<usize, CoreError> {
        self.inner.remove_events_after(game_id, cutoff).await
    }
}

#[async_trait]
impl ThoughtStore for GatedStore {
    async fn append_thought(&self, thought: &Thought) -> Result<(), CoreError> { self.inner.append_thought(thought).await }

    async fn thought_page(&self, scope: SeatScope, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        self.inner.thought_page(scope, page).await
    }
}

#[tokio::test]
async fn resume_job_does_not_publish_game_until_replay_is_ready() {
    let path = temp_db_path("resume-race");
    let game_id = agent_knights_core::GameId::new();
    let seat = SeatId::from_index(0);
    let other = SeatId::from_index(1);
    let now = chrono::Utc::now();
    let recorded_action = boolean_action(seat);
    let metadata = GameMetadata {
        game_id,
        terminal: None,
        round: 0,
        turn: 0,
        phase: String::new(),
        step: None,
        active_seat: None,
        priority_seat: None,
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
        created_at: now,
        updated_at: now,
    };
    let sqlite = Arc::new(SqliteStore::open(&path).unwrap());
    sqlite
        .save_game(&GameRecord {
            metadata,
            setup: resume_setup(),
        })
        .await
        .unwrap();
    sqlite
        .append_game_action(&CommittedGameAction {
            game_id,
            action_id: recorded_action.action_id,
            seat,
            payload: GameActionPayload::Boolean(true),
            committed_at: now,
            simulator_revision: None,
            priority_prompt_policy: None,
        })
        .await
        .unwrap();

    let (allow_metadata, _) = tokio::sync::watch::channel(false);
    let metadata_update_started = Arc::new(tokio::sync::Notify::new());
    let gated = Arc::new(GatedStore {
        inner: sqlite,
        allow_metadata: allow_metadata.clone(),
        metadata_update_started: metadata_update_started.clone(),
    });
    let game_store: Arc<dyn GameStore> = gated.clone();
    let message_store: Arc<dyn MessageStore> = gated.clone();
    let timeline: Arc<dyn GameTimeline> = gated.clone();
    let driver: Arc<dyn EngineDriver> = Arc::new(FakeEngineDriver::new(vec![
        FakeEngineStep::Decision {
            action: recorded_action,
            snapshot: Some(snapshot_with_hands(2)),
        },
        FakeEngineStep::Decision {
            action: priority_action(other),
            snapshot: Some(snapshot_with_hands(2)),
        },
    ]));
    let service = GameService::new(GameServiceConfig {
        token_signer: TokenSigner::new(token_config("resume-secret")),
        catalog: Arc::new(CardCatalog::new(fixture_path())),
        importer: DeckImporter::new("agent-knights-tests").unwrap(),
        engine_driver: driver,
        timeline,
        game_store: Some(game_store),
        message_store: Some(message_store),
        default_max_turns: 5,
        default_message_timeout: Duration::seconds(30),
        default_action_timeout: Duration::seconds(120),
    });

    let entered = metadata_update_started.notified();
    let status = service.resume_game(game_id).await.unwrap();
    assert_eq!(status.state, ResumeState::Resuming);
    tokio::time::timeout(StdDuration::from_secs(2), entered)
        .await
        .expect("replay never reached the metadata persist gate");

    assert_eq!(service.resume_status(game_id).await.unwrap().state, ResumeState::Resuming);
    match service.game(game_id) {
        Err(GameError::Core(CoreError::GameNotFound(id))) if id == game_id => {}
        Err(other) => panic!("expected game not found, got {other:?}"),
        Ok(_) => panic!("game must not be live before replay readiness"),
    }
    let still_resuming = service.resume_game(game_id).await.unwrap();
    assert_eq!(still_resuming.state, ResumeState::Resuming);

    allow_metadata.send(true).unwrap();
    let deadline = Instant::now() + StdDuration::from_secs(2);
    let ready = loop {
        let status = service.resume_status(game_id).await.unwrap();
        match status.state {
            ResumeState::Ready => break status,
            ResumeState::Failed => panic!("resume failed: {:?}", status.message),
            ResumeState::Resuming => {}
        }
        assert!(Instant::now() < deadline, "resume did not become ready");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    };
    assert_eq!(ready.phase, ResumePhase::Ready);
    assert!(service.game(game_id).is_ok());
    assert_eq!(service.resume_game(game_id).await.unwrap().state, ResumeState::Ready);
    service.shutdown();
    cleanup_db(&path);
}
