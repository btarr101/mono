use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration as StdDuration, Instant},
};

use agent_knights_core::{
    CoreError, GameActionChoices, GameActionId, GameActionPayload, GameStateView, GameStatus, HistoryPageRequest, HistoryPayload,
    MessageId, PendingGameAction, PriorityActionView, SeatId, ThoughtPageRequest, TokenConfig, UpdateEvent,
};
use agent_knights_game::{GameError, SeatHandle};
use agent_knights_mtg::{EngineOutcome, EnginePlayer, EngineSnapshot, FakeEngineDriver, FakeEngineStep, RawGameEvent};
use agent_knights_simulator::{Simulator, SimulatorConfig, StoreConfig};
use chrono::Duration;

const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";

fn fixture_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared/agent-knights-mtg/tests/fixtures/cards_small.json")
}

fn simulator_config() -> SimulatorConfig {
    SimulatorConfig::new(fixture_path())
        .with_token_config(TokenConfig::new(
            "agent-knights",
            b"test-secret".to_vec(),
            Duration::seconds(3600),
        ))
        .with_store(StoreConfig::Memory)
        .with_default_max_turns(5)
        .with_default_message_timeout(Duration::seconds(30))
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

async fn wait_for_pending(seat: &SeatHandle) -> PendingGameAction {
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

fn history_summaries(history: &agent_knights_core::HistoryPage) -> Vec<String> {
    history
        .events
        .iter()
        .filter_map(|event| match &event.payload {
            HistoryPayload::Game(game) => Some(game.summary.clone()),
            HistoryPayload::ThoughtRecorded(_) => None,
        })
        .collect()
}

#[tokio::test]
async fn in_process_four_seat_flow_history_privacy_and_messages() {
    let snapshot = snapshot_with_hands(4);
    let boolean_action = PendingGameAction::new(
        GameActionId::new(),
        SeatId::from_index(0),
        GameActionChoices::Boolean {
            description: "Accept?".to_owned(),
            can_accept: true,
            source: None,
            source_name: None,
        },
    );
    let number_action = PendingGameAction::new(
        GameActionId::new(),
        SeatId::from_index(2),
        GameActionChoices::Number {
            description: "Choose a number".to_owned(),
            min: 1,
            max: 3,
            is_x_value: false,
            source: None,
        },
    );
    let steps = vec![
        FakeEngineStep::Decision {
            action: boolean_action,
            snapshot: Some(snapshot.clone()),
        },
        FakeEngineStep::Decision {
            action: priority_action(SeatId::from_index(1)),
            snapshot: Some(snapshot.clone()),
        },
        FakeEngineStep::Decision {
            action: number_action,
            snapshot: Some(snapshot.clone()),
        },
        FakeEngineStep::Decision {
            action: priority_action(SeatId::from_index(3)),
            snapshot: Some(snapshot.clone()),
        },
        FakeEngineStep::Finish {
            outcome: EngineOutcome {
                outcome: Some(agent_knights_core::GameOutcome::Winner {
                    seat: SeatId::from_index(0),
                    reason: "test".to_owned(),
                }),
                error: None,
            },
            snapshot: Some(snapshot),
            events: vec![
                RawGameEvent {
                    turn: 1,
                    kind: "Cast".to_owned(),
                    actor: Some(SeatId::from_index(0)),
                    object: Some("Sol Ring".to_owned()),
                    source: None,
                    summary: "Cast: Sol Ring".to_owned(),
                    amount: None,
                    life: None,
                },
                RawGameEvent {
                    turn: 1,
                    kind: "Draw".to_owned(),
                    actor: Some(SeatId::from_index(0)),
                    object: Some("Seat 0 Top".to_owned()),
                    source: None,
                    summary: "Draw: Seat 0 Top".to_owned(),
                    amount: None,
                    life: None,
                },
                RawGameEvent {
                    turn: 1,
                    kind: "Draw".to_owned(),
                    actor: Some(SeatId::from_index(1)),
                    object: Some("Seat 1 Top".to_owned()),
                    source: None,
                    summary: "Draw: Seat 1 Top".to_owned(),
                    amount: None,
                    life: None,
                },
            ],
        },
    ];

    let simulator = Simulator::with_engine_driver(simulator_config(), Arc::new(FakeEngineDriver::new(steps)))
        .await
        .unwrap();
    let created = simulator
        .game_service()
        .create_game(agent_knights_core::GameSetup {
            decks: vec![DECK.to_owned(); 4],
            deck_names: None,
            player_names: Some(["Alice", "Bob", "Carol", "Dave"].into_iter().map(str::to_owned).collect()),
            base_seed: Some(7),
            max_turns: Some(3),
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
        })
        .await
        .unwrap();
    assert_eq!(created.seat_tokens.len(), 4);

    let seats: Vec<SeatHandle> = created
        .seat_tokens
        .iter()
        .map(|token| created.game.seat(token).unwrap())
        .collect();

    let journal0 = simulator.thought_service().journal(&created.seat_tokens[0]).unwrap();
    let journal1 = simulator.thought_service().journal(&created.seat_tokens[1]).unwrap();
    journal0.record("seat zero thought".to_owned()).await.unwrap();
    journal1.record("seat one thought".to_owned()).await.unwrap();
    assert_eq!(
        journal0
            .entries(ThoughtPageRequest::first(10).unwrap())
            .await
            .unwrap()
            .thoughts
            .len(),
        1
    );

    let message = seats[0].send_message("table talk".to_owned()).await.unwrap();
    assert_eq!(message.message_id, MessageId::from_raw(1));
    let page = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    assert_eq!(page.messages.len(), 1);
    assert_eq!(page.round.as_ref().unwrap().current_responder, SeatId::from_index(1));
    let advanced = seats[1].pass_message_priority().await.unwrap().expect("round advances");
    assert_eq!(advanced.current_responder, SeatId::from_index(2));
    for seat in [2, 3, 0] {
        seats[seat].pass_message_priority().await.unwrap();
    }
    let closed = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    assert_eq!(closed.round, None);

    let pending0 = wait_for_pending(&seats[0]).await;
    seats[0]
        .submit_game_action(pending0.action_id, GameActionPayload::Boolean(true))
        .await
        .unwrap();

    let pending1 = wait_for_pending(&seats[1]).await;
    seats[1]
        .submit_game_action(pending1.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();

    let pending2 = wait_for_pending(&seats[2]).await;
    seats[2]
        .submit_game_action(pending2.action_id, GameActionPayload::Number(2))
        .await
        .unwrap();

    let pending3 = wait_for_pending(&seats[3]).await;
    seats[3]
        .submit_game_action(pending3.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();

    wait_for_terminal(&created.game).await;
    let metadata = created.game.metadata().unwrap();
    assert_eq!(metadata.status, GameStatus::Finished);
    assert_eq!(
        metadata.outcome,
        Some(agent_knights_core::GameOutcome::Winner {
            seat: SeatId::from_index(0),
            reason: "test".to_owned(),
        })
    );

    match created.game.viewer(None).unwrap().state().unwrap() {
        GameStateView::Public(state) => {
            assert_eq!(state.players.len(), 4);
            assert!(state.battlefield.is_empty());
        }
        GameStateView::Seat(_) => panic!("expected public state"),
        GameStateView::Full(_) => panic!("expected public state"),
    }
    match seats[0].state().unwrap() {
        GameStateView::Seat(state) => {
            assert_eq!(state.hand.len(), 1);
            assert_eq!(state.hand[0].name, "Seat 0 Secret");
        }
        GameStateView::Public(_) => panic!("expected seat state"),
        GameStateView::Full(_) => panic!("expected seat state"),
    }
    match seats[1].state().unwrap() {
        GameStateView::Seat(state) => {
            assert_eq!(state.hand.len(), 1);
            assert_eq!(state.hand[0].name, "Seat 1 Secret");
        }
        GameStateView::Public(_) => panic!("expected seat state"),
        GameStateView::Full(_) => panic!("expected seat state"),
    }
    for token in [created.spectator_token.as_token(), created.admin_token.as_token()] {
        match created.game.viewer(Some(token)).unwrap().state().unwrap() {
            GameStateView::Full(state) => {
                assert_eq!(state.hidden.len(), 4);
                for index in 0..4 {
                    assert_eq!(state.hidden[index].hand[0].name, format!("Seat {index} Secret"));
                }
            }
            GameStateView::Public(_) => panic!("expected full state"),
            GameStateView::Seat(_) => panic!("expected full state"),
        }
    }

    let public_history = created
        .game
        .viewer(None)
        .unwrap()
        .history(HistoryPageRequest { offset: 0, limit: 10 })
        .await
        .unwrap();
    assert_eq!(public_history.total, 1);
    assert_eq!(history_summaries(&public_history), vec!["Cast: Sol Ring"]);

    let seat0_history = created
        .game
        .viewer(Some(created.seat_tokens[0].as_token()))
        .unwrap()
        .history(HistoryPageRequest { offset: 0, limit: 10 })
        .await
        .unwrap();
    assert_eq!(seat0_history.total, 3);
    assert!(history_summaries(&seat0_history).contains(&"Draw: Seat 0 Top".to_owned()));
    assert!(!history_summaries(&seat0_history).contains(&"Draw: Seat 1 Top".to_owned()));
    assert!(seat0_history.events.iter().any(|event| match &event.payload {
        HistoryPayload::ThoughtRecorded(thought) => thought.text == "seat zero thought",
        HistoryPayload::Game(_) => false,
    }));

    let seat1_history = created
        .game
        .viewer(Some(created.seat_tokens[1].as_token()))
        .unwrap()
        .history(HistoryPageRequest { offset: 0, limit: 10 })
        .await
        .unwrap();
    assert_eq!(seat1_history.total, 3);
    assert!(history_summaries(&seat1_history).contains(&"Draw: Seat 1 Top".to_owned()));
    assert!(!history_summaries(&seat1_history).contains(&"Draw: Seat 0 Top".to_owned()));
    assert!(!seat1_history.events.iter().any(|event| match &event.payload {
        HistoryPayload::ThoughtRecorded(thought) => thought.text == "seat zero thought",
        HistoryPayload::Game(_) => false,
    }));

    let seat2_history = created
        .game
        .viewer(Some(created.seat_tokens[2].as_token()))
        .unwrap()
        .history(HistoryPageRequest { offset: 0, limit: 10 })
        .await
        .unwrap();
    assert_eq!(seat2_history.total, 1);

    for token in [created.spectator_token.as_token(), created.admin_token.as_token()] {
        let full_history = created
            .game
            .viewer(Some(token))
            .unwrap()
            .history(HistoryPageRequest { offset: 0, limit: 10 })
            .await
            .unwrap();
        assert_eq!(full_history.total, 5);
        let page = created
            .game
            .viewer(Some(token))
            .unwrap()
            .history(HistoryPageRequest { offset: 0, limit: 2 })
            .await
            .unwrap();
        assert_eq!(page.events.len(), 2);
        assert_eq!(page.next_offset, Some(2));
    }

    simulator.shutdown();
}

#[tokio::test(start_paused = true)]
async fn message_timeout_auto_passes_through_facade() {
    let simulator = Simulator::with_engine_driver(
        simulator_config().with_default_message_timeout(Duration::seconds(1)),
        Arc::new(FakeEngineDriver::new(vec![FakeEngineStep::Decision {
            action: priority_action(SeatId::from_index(0)),
            snapshot: Some(snapshot_with_hands(2)),
        }])),
    )
    .await
    .unwrap();
    let created = simulator
        .game_service()
        .create_game(agent_knights_core::GameSetup {
            decks: vec![DECK.to_owned(), DECK.to_owned()],
            deck_names: None,
            player_names: None,
            base_seed: Some(7),
            max_turns: Some(1),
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
        })
        .await
        .unwrap();
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();
    wait_for_pending(&seat0).await;

    seat0.send_message("start".to_owned()).await.unwrap();
    tokio::task::yield_now().await;
    tokio::time::advance(StdDuration::from_secs(2)).await;
    for _ in 0..5 {
        tokio::task::yield_now().await;
    }

    let page = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    let round = page.round.expect("round still active");
    assert_eq!(round.current_responder, SeatId::from_index(0));

    match seat1.pass_message_priority().await {
        Err(GameError::Core(CoreError::MessagePriorityExpired)) => {}
        other => panic!("expected MessagePriorityExpired, got {other:?}"),
    }

    simulator.shutdown();
}
