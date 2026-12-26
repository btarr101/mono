mod common;

use std::{sync::Arc, time::Duration as StdDuration};

use agent_knights_core::{
    CoreError, GameActionPayload, GameStateView, GameStatus, HistoryPageRequest, HistoryPayload, MessageId, SeatId,
    ThoughtPageRequest,
};
use agent_knights_game::{GameError, SeatHandle};
use agent_knights_mtg::{EngineOutcome, FakeEngineDriver, FakeEngineStep, RawGameEvent};
use agent_knights_simulator::{Simulator, SimulatorConfig, StoreConfig};
use chrono::Duration;
use common::{
    DECK, boolean_action, number_action, priority_action, simulator_config as base_simulator_config, snapshot_with_hands,
    summaries as history_summaries, wait_for_pending, wait_for_terminal,
};

fn simulator_config() -> SimulatorConfig { base_simulator_config(StoreConfig::Memory, "test-secret", Duration::seconds(30)) }

#[tokio::test]
async fn in_process_four_seat_flow_history_privacy_and_messages() {
    let snapshot = snapshot_with_hands(4);
    let boolean_action = boolean_action(SeatId::from_index(0));
    let number_action = number_action(SeatId::from_index(2));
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
            outcome: EngineOutcome::Finished {
                outcome: agent_knights_core::GameOutcome::Winner {
                    seat: SeatId::from_index(0),
                    reason: "test".to_owned(),
                },
            },
            snapshot: Some(snapshot),
            events: vec![
                RawGameEvent {
                    turn: 1,
                    kind: "Cast".to_owned(),
                    category: agent_knights_core::HistoryEventCategory::Other,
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
                    category: agent_knights_core::HistoryEventCategory::Card,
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
                    category: agent_knights_core::HistoryEventCategory::Card,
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
            seats: ["Alice", "Bob", "Carol", "Dave"]
                .into_iter()
                .map(|player_name| agent_knights_core::SeatSetup {
                    player_name: Some(player_name.to_owned()),
                    ..agent_knights_core::SeatSetup::new(DECK)
                })
                .collect(),
            base_seed: Some(7),
            max_turns: Some(3),
            message_timeout: None,
            action_timeout: None,
            table_talk: None,
            tts_enabled: None,
            tts_speed: None,
            tts_instructions: None,
            priority_prompt_policy: None,
            simulator_revision: None,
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
    let metadata = created.game.metadata();
    assert_eq!(metadata.status(), GameStatus::Finished);
    assert_eq!(
        metadata.terminal.as_ref().and_then(agent_knights_core::GameTerminal::outcome),
        Some(&agent_knights_core::GameOutcome::Winner {
            seat: SeatId::from_index(0),
            reason: "test".to_owned(),
        })
    );

    match created.game.viewer(None).unwrap().state() {
        GameStateView::Public(state) => {
            assert_eq!(state.players.len(), 4);
            assert!(state.battlefield.is_empty());
        }
        GameStateView::Seat(_) => panic!("expected public state"),
        GameStateView::Full(_) => panic!("expected public state"),
    }
    match seats[0].state() {
        GameStateView::Seat(state) => {
            assert_eq!(state.hand.len(), 1);
            assert_eq!(state.hand[0].name, "Seat 0 Secret");
        }
        GameStateView::Public(_) => panic!("expected seat state"),
        GameStateView::Full(_) => panic!("expected seat state"),
    }
    match seats[1].state() {
        GameStateView::Seat(state) => {
            assert_eq!(state.hand.len(), 1);
            assert_eq!(state.hand[0].name, "Seat 1 Secret");
        }
        GameStateView::Public(_) => panic!("expected seat state"),
        GameStateView::Full(_) => panic!("expected seat state"),
    }
    for token in [created.spectator_token.as_token(), created.admin_token.as_token()] {
        match created.game.viewer(Some(token)).unwrap().state() {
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
            seats: vec![agent_knights_core::SeatSetup::new(DECK); 2],
            base_seed: Some(7),
            max_turns: Some(1),
            message_timeout: None,
            action_timeout: None,
            table_talk: None,
            tts_enabled: None,
            tts_speed: None,
            tts_instructions: None,
            priority_prompt_policy: None,
            simulator_revision: None,
            simulator_revision_segments: None,
            lazy_priority_seats: None,
        })
        .await
        .unwrap();
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();
    wait_for_pending(&seat0).await;

    seat0.send_message("start".to_owned()).await.unwrap();
    tokio::time::advance(StdDuration::from_secs(2)).await;
    for _ in 0..10_000 {
        let page = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
        if page
            .round
            .as_ref()
            .is_some_and(|round| round.current_responder == SeatId::from_index(0))
        {
            break;
        }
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
