use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use agent_knights_core::{
    GameActionChoices, GameActionId, GameActionPayload, ManaPaymentAction, ManaPaymentInput, PendingGameAction, ProliferateInput,
    SeatId,
};
use agent_knights_mtg::{
    CardCatalog, EngineDriver, EngineEvent, EngineOutcome, EngineSetup, FakeEngineDriver, FakeEngineStep, IronsmithEngine,
    PreparedSeat, validate_deck_text,
};

const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";

fn fixture_path() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cards_small.json") }

fn default_reply(action: &PendingGameAction) -> GameActionPayload {
    match &action.choices {
        GameActionChoices::Priority { actions } => {
            let index = actions
                .iter()
                .find(|action| action.kind == "pass_priority")
                .or_else(|| actions.first())
                .map(|action| action.index)
                .unwrap_or(0);
            GameActionPayload::Priority { action_index: index }
        }
        GameActionChoices::Boolean { .. } => GameActionPayload::Boolean(false),
        GameActionChoices::Number { min, .. } => GameActionPayload::Number(*min),
        GameActionChoices::Text { initial_value, .. } => GameActionPayload::Text(initial_value.clone().unwrap_or_default()),
        GameActionChoices::Objects { candidates, min, .. } => GameActionPayload::Objects(
            candidates
                .iter()
                .filter(|candidate| candidate.legal)
                .take(*min)
                .map(|candidate| candidate.object_id)
                .collect(),
        ),
        GameActionChoices::Options { .. } => GameActionPayload::Options(Vec::new()),
        GameActionChoices::Order { items, .. } => GameActionPayload::Objects(items.iter().map(|item| item.object_id).collect()),
        GameActionChoices::Attackers { .. } => GameActionPayload::Attackers(Vec::new()),
        GameActionChoices::Blockers { .. } => GameActionPayload::Blockers(Vec::new()),
        GameActionChoices::Distribution { .. } => GameActionPayload::Distribution(Vec::new()),
        GameActionChoices::Colors { .. } => GameActionPayload::Colors(Vec::new()),
        GameActionChoices::Counters { .. } => GameActionPayload::Counters(Vec::new()),
        GameActionChoices::Partition { .. } => GameActionPayload::Partition(Vec::new()),
        GameActionChoices::Proliferate { .. } => GameActionPayload::Proliferate(ProliferateInput {
            permanents: Vec::new(),
            players: Vec::new(),
        }),
        GameActionChoices::Targets { .. } => GameActionPayload::Targets(Vec::new()),
        GameActionChoices::ManaPayment { .. } => GameActionPayload::ManaPayment(ManaPaymentInput {
            action: ManaPaymentAction::Cancel,
            source: None,
            ability_index: None,
        }),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ironsmith_engine_emits_and_accepts_decisions() {
    let catalog = Arc::new(CardCatalog::new(fixture_path()));
    let deck = validate_deck_text(&catalog, DECK, "Plains".to_owned(), None).unwrap();
    let setup = EngineSetup {
        seats: vec![
            PreparedSeat {
                seat: SeatId::from_index(0),
                player_name: "Alice".to_owned(),
                deck: deck.clone(),
            },
            PreparedSeat {
                seat: SeatId::from_index(1),
                player_name: "Bob".to_owned(),
                deck,
            },
        ],
        seed: 7,
        max_turns: 1,
    };
    let driver = IronsmithEngine::new(catalog);
    let mut session = driver.spawn(setup).unwrap();
    let mut decisions = 0usize;

    let finished = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match session.next_event().await {
                Some(EngineEvent::Decision(request)) => {
                    decisions += 1;
                    let payload = default_reply(&request.action);
                    let accepted = request
                        .action
                        .parse_submission(payload)
                        .expect("test reply should match offered choices");
                    let _ = request.responder.send(accepted);
                }
                Some(EngineEvent::Events { .. }) => {}
                Some(EngineEvent::TurnCompleted { .. }) => {}
                Some(EngineEvent::Finished { .. }) => return true,
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                None => return false,
            }
        }
    })
    .await
    .unwrap_or(false);

    assert!(finished, "engine did not finish before timeout");
    assert!(decisions > 0, "engine should ask for at least one decision");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ironsmith_engine_autopays_mana_and_skips_pass_only_priority() {
    const SPELL_DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n1 Savannah Lions\n98 Plains\n";

    let catalog = Arc::new(CardCatalog::new(fixture_path()));
    let deck = validate_deck_text(&catalog, SPELL_DECK, "Spells".to_owned(), None).unwrap();
    let setup = EngineSetup {
        seats: vec![
            PreparedSeat {
                seat: SeatId::from_index(0),
                player_name: "Alice".to_owned(),
                deck: deck.clone(),
            },
            PreparedSeat {
                seat: SeatId::from_index(1),
                player_name: "Bob".to_owned(),
                deck,
            },
        ],
        seed: 7,
        max_turns: 2,
    };
    let driver = IronsmithEngine::new(catalog);
    let mut session = driver.spawn(setup).unwrap();
    let mut cast_spell = false;
    let mut saw_priority = false;

    let finished = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match session.next_event().await {
                Some(EngineEvent::Decision(request)) => match &request.action.choices {
                    GameActionChoices::Priority { actions } => {
                        saw_priority = true;
                        let non_pass = actions.iter().any(|action| action.kind != "pass_priority");
                        assert!(non_pass, "pass-only priority window should be auto-passed: {actions:?}");
                        let index = [
                            "keep_opening_hand",
                            "begin_game",
                            "continue_pregame",
                            "play_land",
                            "cast_spell",
                        ]
                        .iter()
                        .find_map(|wanted| actions.iter().find(|action| action.kind == *wanted))
                        .or_else(|| actions.iter().find(|action| action.kind == "pass_priority"))
                        .or_else(|| actions.first())
                        .map(|action| action.index)
                        .unwrap_or(0);
                        if actions.get(index).is_some_and(|action| action.kind == "cast_spell") {
                            cast_spell = true;
                        }
                        let accepted = request
                            .action
                            .parse_submission(GameActionPayload::Priority { action_index: index })
                            .expect("test reply should match offered choices");
                        let _ = request.responder.send(accepted);
                    }
                    GameActionChoices::ManaPayment { .. } => {
                        panic!("unambiguous mana payment should be auto-paid, not surfaced to the seat");
                    }
                    _ => {
                        let payload = default_reply(&request.action);
                        let accepted = request
                            .action
                            .parse_submission(payload)
                            .expect("test reply should match offered choices");
                        let _ = request.responder.send(accepted);
                    }
                },
                Some(EngineEvent::Events { .. }) => {}
                Some(EngineEvent::TurnCompleted { .. }) => {}
                Some(EngineEvent::Finished { .. }) => return true,
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                None => return false,
            }
        }
    })
    .await
    .unwrap_or(false);

    assert!(finished, "engine did not finish before timeout");
    assert!(saw_priority, "engine should ask for at least one non-pass priority decision");
    assert!(cast_spell, "expected a cast_spell priority decision");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ironsmith_engine_emits_events_mid_turn_and_across_turns() {
    let catalog = Arc::new(CardCatalog::new(fixture_path()));
    let deck = validate_deck_text(&catalog, DECK, "Plains".to_owned(), None).unwrap();
    let setup = EngineSetup {
        seats: vec![
            PreparedSeat {
                seat: SeatId::from_index(0),
                player_name: "Alice".to_owned(),
                deck: deck.clone(),
            },
            PreparedSeat {
                seat: SeatId::from_index(1),
                player_name: "Bob".to_owned(),
                deck,
            },
        ],
        seed: 7,
        max_turns: 2,
    };
    let driver = IronsmithEngine::new(catalog);
    let mut session = driver.spawn(setup).unwrap();
    let mut events_per_turn = [0usize; 3];
    let mut completed_turns = 0usize;
    let mut events_before_first_completion = false;

    let finished = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match session.next_event().await {
                Some(EngineEvent::Events { events }) => {
                    if completed_turns == 0 && !events.is_empty() {
                        events_before_first_completion = true;
                    }
                    for event in events {
                        if let Some(slot) = events_per_turn.get_mut(event.turn as usize) {
                            *slot += 1;
                        }
                    }
                }
                Some(EngineEvent::Decision(request)) => {
                    let payload = default_reply(&request.action);
                    let accepted = request
                        .action
                        .parse_submission(payload)
                        .expect("test reply should match offered choices");
                    let _ = request.responder.send(accepted);
                }
                Some(EngineEvent::TurnCompleted { turn, events }) => {
                    completed_turns += 1;
                    for event in events {
                        assert_eq!(event.turn, turn);
                        if let Some(slot) = events_per_turn.get_mut(turn as usize) {
                            *slot += 1;
                        }
                    }
                }
                Some(EngineEvent::Finished { .. }) => return true,
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                None => return false,
            }
        }
    })
    .await
    .unwrap_or(false);

    assert!(finished, "engine did not finish before timeout");
    assert!(
        events_before_first_completion,
        "events should be emitted while a turn is still running"
    );
    assert_eq!(completed_turns, 2);
    assert!(events_per_turn[1] > 0, "turn 1 should record events");
    assert!(
        events_per_turn[2] > 0,
        "turn 2 should record events after the per-turn cursor reset"
    );
}

#[tokio::test]
async fn fake_engine_driver_records_submitted_replies() {
    let action = PendingGameAction::new(
        GameActionId::new(),
        SeatId::from_index(0),
        GameActionChoices::Boolean {
            description: "Accept?".to_owned(),
            can_accept: true,
            source: None,
            source_name: None,
        },
    );
    let driver = FakeEngineDriver::new(vec![
        FakeEngineStep::Decision {
            action: action.clone(),
            snapshot: None,
        },
        FakeEngineStep::Finish {
            outcome: EngineOutcome {
                outcome: None,
                error: Some("test finish".to_owned()),
            },
            snapshot: None,
            events: Vec::new(),
        },
    ]);
    let setup = EngineSetup {
        seats: Vec::new(),
        seed: 0,
        max_turns: 1,
    };
    let mut session = driver.spawn(setup).unwrap();

    match session.next_event().await {
        Some(EngineEvent::Decision(request)) => {
            assert_eq!(request.action, action);
            let accepted = request.action.parse_submission(GameActionPayload::Boolean(true)).unwrap();
            request.responder.send(accepted).unwrap();
        }
        _ => panic!("expected decision event"),
    }
    match session.next_event().await {
        Some(EngineEvent::Finished { .. }) => {}
        _ => panic!("expected finished event"),
    }
    assert_eq!(driver.replies(), vec![GameActionPayload::Boolean(true)]);
}
