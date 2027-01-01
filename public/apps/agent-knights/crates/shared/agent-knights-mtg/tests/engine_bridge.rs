use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use agent_knights_core::{
    ActionRejection, AttackTargetInput, AttackTargetView, AttackerInput, EventVisibility, GameActionChoices, GameActionId,
    GameActionPayload, ManaPaymentAction, ManaPaymentInput, PendingGameAction, PriorityPromptPolicy, ProliferateInput, SeatId,
    SimulatorRevision,
};
use agent_knights_mtg::{
    CardCatalog, DecisionVerdict, EngineDriver, EngineEvent, EngineOutcome, EngineSession, EngineSetup, FakeEngineDriver,
    FakeEngineStep, IronsmithEngine, MtgError, PreparedSeat, RawGameEvent, ReplayAction, validate_deck_text,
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
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
        lazy_priority_seats: Vec::new(),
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
                Some(EngineEvent::Events { .. } | EngineEvent::ReplayProgress { .. }) => {}
                Some(EngineEvent::ReplayFailed { error }) => panic!("replay failed: {error}"),
                Some(EngineEvent::TurnCompleted { .. }) => {}
                Some(EngineEvent::Finished { .. }) => return true,
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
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
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
        lazy_priority_seats: Vec::new(),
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
                Some(EngineEvent::Events { .. } | EngineEvent::ReplayProgress { .. }) => {}
                Some(EngineEvent::ReplayFailed { error }) => panic!("replay failed: {error}"),
                Some(EngineEvent::TurnCompleted { .. }) => {}
                Some(EngineEvent::Finished { .. }) => return true,
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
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
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
        lazy_priority_seats: Vec::new(),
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
                Some(EngineEvent::ReplayProgress { .. }) => {}
                Some(EngineEvent::ReplayFailed { error }) => panic!("replay failed: {error}"),
                Some(EngineEvent::Finished { .. }) => return true,
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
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
            outcome: EngineOutcome::Aborted {
                error: "test finish".to_owned(),
            },
            snapshot: None,
            events: Vec::new(),
        },
    ]);
    let setup = EngineSetup {
        seats: Vec::new(),
        seed: 0,
        max_turns: 1,
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
        lazy_priority_seats: Vec::new(),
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

fn raw_event(summary: &str) -> RawGameEvent {
    RawGameEvent {
        turn: 1,
        kind: "Cast".to_owned(),
        category: agent_knights_core::HistoryEventCategory::Other,
        actor: Some(SeatId::from_index(0)),
        object: Some(summary.to_owned()),
        source: None,
        summary: summary.to_owned(),
        amount: None,
        life: None,
    }
}

fn boolean_choices() -> GameActionChoices {
    GameActionChoices::Boolean {
        description: "Accept?".to_owned(),
        can_accept: true,
        source: None,
        source_name: None,
    }
}

fn number_choices() -> GameActionChoices {
    GameActionChoices::Number {
        description: "Choose a number".to_owned(),
        min: 1,
        max: 3,
        is_x_value: false,
        source: None,
    }
}

fn finish_step() -> FakeEngineStep {
    FakeEngineStep::Finish {
        outcome: EngineOutcome::Aborted {
            error: "test finish".to_owned(),
        },
        snapshot: None,
        events: Vec::new(),
    }
}

#[tokio::test]
async fn fake_engine_replay_suppresses_prefix_events_and_stops_at_pending_decision() {
    let first = PendingGameAction::new(GameActionId::new(), SeatId::from_index(0), boolean_choices());
    let second = PendingGameAction::new(GameActionId::new(), SeatId::from_index(1), number_choices());
    let steps = vec![
        FakeEngineStep::Events {
            events: vec![raw_event("prefix")],
        },
        FakeEngineStep::Decision {
            action: first,
            snapshot: None,
        },
        FakeEngineStep::Events {
            events: vec![raw_event("after first")],
        },
        FakeEngineStep::TurnCompleted {
            turn: 1,
            events: vec![raw_event("turn done")],
        },
        FakeEngineStep::Decision {
            action: second.clone(),
            snapshot: None,
        },
        finish_step(),
    ];
    let driver = FakeEngineDriver::new(steps);
    let setup = EngineSetup {
        seats: Vec::new(),
        seed: 0,
        max_turns: 1,
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
        lazy_priority_seats: Vec::new(),
    };
    let replay = vec![ReplayAction {
        seat: SeatId::from_index(0),
        payload: GameActionPayload::Boolean(true),
        simulator_revision: SimulatorRevision::CURRENT,
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
    }];
    let mut session = driver.spawn_replay(setup, replay).unwrap();

    let mut progress = Vec::new();
    loop {
        match session.next_event().await {
            Some(EngineEvent::ReplayProgress { replayed, total }) => progress.push((replayed, total)),
            Some(EngineEvent::Decision(request)) => {
                assert_eq!(request.action, second);
                let accepted = request.action.parse_submission(GameActionPayload::Number(2)).unwrap();
                request.responder.send(accepted).unwrap();
                break;
            }
            Some(EngineEvent::Events { .. }) => panic!("replayed prefix events must be suppressed"),
            Some(EngineEvent::TurnCompleted { .. }) => panic!("replayed turn completions must be suppressed"),
            Some(EngineEvent::ReplayFailed { error }) => panic!("replay failed: {error}"),
            Some(EngineEvent::Finished { .. }) => panic!("replay finished before pending decision"),
            Some(EngineEvent::ReplaySnapshot { .. }) => {},
            Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
            None => panic!("engine closed"),
        }
    }
    assert_eq!(progress, vec![(1, 1)]);
    match session.next_event().await {
        Some(EngineEvent::Finished { .. }) => {}
        _ => panic!("expected finished event"),
    }
    assert_eq!(
        driver.replies(),
        vec![GameActionPayload::Boolean(true), GameActionPayload::Number(2)]
    );
}

#[tokio::test]
async fn fake_engine_empty_replay_suppresses_persisted_events() {
    let action = PendingGameAction::new(GameActionId::new(), SeatId::from_index(0), boolean_choices());
    let driver = FakeEngineDriver::new(vec![
        FakeEngineStep::Events {
            events: vec![raw_event("persisted")],
        },
        FakeEngineStep::Decision {
            action: action.clone(),
            snapshot: None,
        },
        finish_step(),
    ]);
    let setup = EngineSetup {
        seats: Vec::new(),
        seed: 0,
        max_turns: 1,
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
        lazy_priority_seats: Vec::new(),
    };
    let mut session = driver.spawn_replay(setup, Vec::new()).unwrap();
    match session.next_event().await {
        Some(EngineEvent::Decision(request)) => assert_eq!(request.action, action),
        Some(EngineEvent::Events { .. }) => panic!("empty replay must not re-emit persisted events"),
        other => panic!("expected decision, got {}", event_name(&other)),
    }
}

#[tokio::test]
async fn fake_engine_replay_reports_divergence_and_unused_actions() {
    let action = PendingGameAction::new(GameActionId::new(), SeatId::from_index(0), boolean_choices());
    let setup = EngineSetup {
        seats: Vec::new(),
        seed: 0,
        max_turns: 1,
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
        lazy_priority_seats: Vec::new(),
    };
    let steps = || {
        vec![
            FakeEngineStep::Decision {
                action: action.clone(),
                snapshot: None,
            },
            finish_step(),
        ]
    };

    let driver = FakeEngineDriver::new(steps());
    let mut wrong_seat = driver
        .spawn_replay(
            setup.clone(),
            vec![ReplayAction {
                seat: SeatId::from_index(1),
                payload: GameActionPayload::Boolean(true),
                simulator_revision: SimulatorRevision::CURRENT,
                priority_prompt_policy: PriorityPromptPolicy::Legacy,
            }],
        )
        .unwrap();
    match wrong_seat.next_event().await {
        Some(EngineEvent::ReplayFailed {
            error: MtgError::ReplayDivergence { index: 0, .. },
        }) => {}
        other => panic!("expected seat divergence, got {}", event_name(&other)),
    }

    let driver = FakeEngineDriver::new(steps());
    let mut bad_payload = driver
        .spawn_replay(
            setup.clone(),
            vec![ReplayAction {
                seat: SeatId::from_index(0),
                payload: GameActionPayload::Number(2),
                simulator_revision: SimulatorRevision::CURRENT,
                priority_prompt_policy: PriorityPromptPolicy::Legacy,
            }],
        )
        .unwrap();
    match bad_payload.next_event().await {
        Some(EngineEvent::ReplayFailed {
            error: MtgError::ReplayDivergence { index: 0, .. },
        }) => {}
        other => panic!("expected payload divergence, got {}", event_name(&other)),
    }

    let driver = FakeEngineDriver::new(steps());
    let mut unused = driver
        .spawn_replay(
            setup,
            vec![
                ReplayAction {
                    seat: SeatId::from_index(0),
                    payload: GameActionPayload::Boolean(true),
                    simulator_revision: SimulatorRevision::CURRENT,
                    priority_prompt_policy: PriorityPromptPolicy::Legacy,
                },
                ReplayAction {
                    seat: SeatId::from_index(0),
                    payload: GameActionPayload::Boolean(true),
                    simulator_revision: SimulatorRevision::CURRENT,
                    priority_prompt_policy: PriorityPromptPolicy::Legacy,
                },
            ],
        )
        .unwrap();
    loop {
        match unused.next_event().await {
            Some(EngineEvent::ReplayProgress { replayed: 1, total: 2 }) => {}
            Some(EngineEvent::ReplayFailed {
                error: MtgError::ReplayUnusedActions { remaining: 1 },
            }) => break,
            other => panic!("expected unused actions, got {}", event_name(&other)),
        }
    }
}

const ATTACK_REQUIREMENT_DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n1 Solitary Warden\n\nDeck\n98 Plains\n";

fn priority_reply_for_construction(action: &PendingGameAction) -> GameActionPayload {
    match &action.choices {
        GameActionChoices::Priority { actions } => {
            let wanted = [
                "keep_opening_hand",
                "begin_game",
                "continue_pregame",
                "play_land",
                "cast_spell",
                "pass_priority",
            ];
            let index = wanted
                .iter()
                .find_map(|kind| actions.iter().find(|action| action.kind == *kind))
                .or_else(|| actions.first())
                .map(|action| action.index)
                .unwrap_or(0);
            GameActionPayload::Priority { action_index: index }
        }
        _ => default_reply(action),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ironsmith_rejects_invalid_attacker_declaration_and_accepts_correction() {
    let catalog = Arc::new(CardCatalog::new(fixture_path()));
    let deck = validate_deck_text(&catalog, ATTACK_REQUIREMENT_DECK, "Wardens".to_owned(), None).unwrap();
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
        max_turns: 5,
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
        lazy_priority_seats: Vec::new(),
    };
    let driver = IronsmithEngine::new(catalog);
    let mut session = driver.spawn(setup).unwrap();
    let mut rejections = Vec::new();
    let mut declaration_rejected = false;

    let finished = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            match session.next_event().await {
                Some(EngineEvent::Decision(request)) => match &request.action.choices {
                    GameActionChoices::Attackers { options }
                        if !declaration_rejected && options.iter().any(|option| option.creature.name == "Solitary Warden") =>
                    {
                        let warden = options
                            .iter()
                            .find(|option| option.creature.name == "Solitary Warden")
                            .expect("guard checked for Solitary Warden");
                        assert!(
                            options.iter().any(|option| option.creature.name == "Isamaru, Hound of Konda"),
                            "Isamaru should also be on the battlefield so Solitary Warden can attack in a group"
                        );
                        let target = match warden.valid_targets.first().expect("warden has a legal target") {
                            AttackTargetView::Player { seat, .. } => AttackTargetInput::Player { seat: *seat },
                            other => panic!("expected a player attack target, got {other:?}"),
                        };
                        let illegal = GameActionPayload::Attackers(vec![AttackerInput {
                            creature: warden.creature.object_id,
                            target,
                        }]);
                        let accepted = request
                            .action
                            .parse_submission(illegal)
                            .expect("core preview accepts the lone declaration");
                        match request.responder.send(accepted).unwrap() {
                            DecisionVerdict::Rejected(rejection) => rejections.push(rejection),
                            DecisionVerdict::Accepted => {
                                panic!("engine must reject Solitary Warden attacking alone")
                            }
                        }

                        let corrected = request
                            .action
                            .parse_submission(GameActionPayload::Attackers(Vec::new()))
                            .expect("empty declaration is legal");
                        assert_eq!(
                            request.responder.send(corrected).unwrap(),
                            DecisionVerdict::Accepted,
                            "corrected declaration should be accepted"
                        );
                        declaration_rejected = true;
                    }
                    _ => {
                        let payload = priority_reply_for_construction(&request.action);
                        let accepted = request
                            .action
                            .parse_submission(payload)
                            .expect("test reply should match offered choices");
                        let verdict = request.responder.send(accepted).unwrap();
                        assert_eq!(verdict, DecisionVerdict::Accepted, "valid action should be accepted");
                    }
                },
                Some(EngineEvent::Events { .. } | EngineEvent::ReplayProgress { .. }) => {}
                Some(EngineEvent::ReplayFailed { error }) => panic!("replay failed: {error}"),
                Some(EngineEvent::TurnCompleted { .. }) => {}
                Some(EngineEvent::Finished { .. }) => return true,
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                None => return false,
            }
        }
    })
    .await
    .unwrap_or(false);

    assert!(finished, "engine did not finish before timeout");
    assert!(
        declaration_rejected,
        "test should have reached the declare attackers decision"
    );
    assert_eq!(rejections.len(), 1);
    match &rejections[0] {
        ActionRejection::InvalidAttackers { .. } => {}
        other => panic!("expected a typed invalid-attackers rejection, got {other:?}"),
    }
}

fn event_name(event: &Option<EngineEvent>) -> &'static str {
    match event {
        Some(EngineEvent::Events { .. }) => "events",
        Some(EngineEvent::ReplayProgress { .. }) => "replay_progress",
        Some(EngineEvent::ReplayFailed { .. }) => "replay_failed",
        Some(EngineEvent::Decision(_)) => "decision",
        Some(EngineEvent::TurnCompleted { .. }) => "turn_completed",
        Some(EngineEvent::Finished { .. }) => "finished",
        Some(EngineEvent::ReplaySnapshot { .. }) => "replay_snapshot",
        Some(EngineEvent::Failed { .. }) => "failed",
        None => "closed",
    }
}

fn plains_engine_setup(catalog: &CardCatalog) -> EngineSetup {
    let deck = validate_deck_text(catalog, DECK, "Plains".to_owned(), None).unwrap();
    EngineSetup {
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
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
        lazy_priority_seats: Vec::new(),
    }
}

async fn play_ironsmith_to_finish(
    session: &mut EngineSession,
    priority_prompt_policy: PriorityPromptPolicy,
) -> (Vec<ReplayAction>, EngineOutcome, agent_knights_mtg::EngineSnapshot) {
    let mut recorded = Vec::new();
    loop {
        match session.next_event().await {
            Some(EngineEvent::Decision(request)) => {
                let payload = default_reply(&request.action);
                let accepted = request.action.parse_submission(payload).expect("test reply should match");
                recorded.push(ReplayAction {
                    seat: request.action.seat,
                    payload: accepted.payload().clone(),
                    simulator_revision: SimulatorRevision::CURRENT,
                    priority_prompt_policy,
                });
                let _ = request.responder.send(accepted);
            }
            Some(EngineEvent::Events { .. } | EngineEvent::TurnCompleted { .. } | EngineEvent::ReplayProgress { .. }) => {}
            Some(EngineEvent::ReplayFailed { error }) => panic!("unexpected replay failure: {error}"),
            Some(EngineEvent::Finished { outcome, snapshot, .. }) => return (recorded, outcome, snapshot),
            Some(EngineEvent::ReplaySnapshot { .. }) => {},
            Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
            None => panic!("engine closed before finishing"),
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ironsmith_replay_reproduces_finished_game_and_rejects_unused_actions() {
    let catalog = Arc::new(CardCatalog::new(fixture_path()));
    let setup = plains_engine_setup(&catalog);
    let driver = IronsmithEngine::new(catalog);

    let (recorded, outcome, snapshot) = tokio::time::timeout(Duration::from_secs(20), async {
        let mut session = driver.spawn(setup.clone()).unwrap();
        play_ironsmith_to_finish(&mut session, PriorityPromptPolicy::Legacy).await
    })
    .await
    .expect("live game timed out");
    assert!(!recorded.is_empty(), "expected at least one decision in the live game");

    let (replayed_outcome, replayed_snapshot) = tokio::time::timeout(Duration::from_secs(20), async {
        let mut session = driver.spawn_replay(setup.clone(), recorded.clone()).unwrap();
        loop {
            match session.next_event().await {
                Some(EngineEvent::Decision(_)) => panic!("all decisions were in the replay log"),
                Some(EngineEvent::Events { .. } | EngineEvent::TurnCompleted { .. }) => {
                    panic!("replay must not re-emit persisted events")
                }
                Some(EngineEvent::ReplayProgress { .. }) => {}
                Some(EngineEvent::ReplayFailed { error }) => panic!("replay failed: {error}"),
                Some(EngineEvent::Finished {
                    outcome,
                    snapshot,
                    events,
                }) => {
                    assert!(events.is_empty(), "replayed events must not be re-emitted");
                    return (outcome, snapshot);
                }
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                None => panic!("engine closed before finishing"),
            }
        }
    })
    .await
    .expect("replayed game timed out");
    assert_eq!(replayed_outcome, outcome);
    assert_eq!(replayed_snapshot, snapshot);

    let mut extra = recorded.clone();
    extra.push(recorded[0].clone());
    let mut session = driver.spawn_replay(setup, extra).unwrap();
    let failure = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match session.next_event().await {
                Some(EngineEvent::ReplayFailed { error }) => return error,
                Some(EngineEvent::Decision(_)) => panic!("replay log should cover every decision"),
                Some(EngineEvent::Finished { .. }) => panic!("unused replay action was not detected"),
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                Some(EngineEvent::Events { .. } | EngineEvent::TurnCompleted { .. } | EngineEvent::ReplayProgress { .. }) => {}
                None => panic!("engine closed before reporting replay failure"),
            }
        }
    })
    .await
    .expect("replay failure timed out");
    match failure {
        MtgError::ReplayUnusedActions { remaining: 1 } => {}
        other => panic!("expected unused action error, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ironsmith_replay_reproduces_pending_decision_and_detects_seat_divergence() {
    let catalog = Arc::new(CardCatalog::new(fixture_path()));
    let setup = plains_engine_setup(&catalog);
    let driver = IronsmithEngine::new(catalog);

    let (recorded, pending) = tokio::time::timeout(Duration::from_secs(20), async {
        let mut session = driver.spawn(setup.clone()).unwrap();
        let mut recorded: Vec<ReplayAction> = Vec::new();
        loop {
            match session.next_event().await {
                Some(EngineEvent::Decision(request)) => {
                    if recorded.len() == 1 {
                        return (recorded, (request.action.seat, request.action.choices));
                    }
                    let payload = default_reply(&request.action);
                    let accepted = request.action.parse_submission(payload).expect("test reply should match");
                    recorded.push(ReplayAction {
                        seat: request.action.seat,
                        payload: accepted.payload().clone(),
                        simulator_revision: SimulatorRevision::CURRENT,
                        priority_prompt_policy: PriorityPromptPolicy::Legacy,
                    });
                    let _ = request.responder.send(accepted);
                }
                Some(EngineEvent::Events { .. } | EngineEvent::TurnCompleted { .. } | EngineEvent::ReplayProgress { .. }) => {}
                Some(EngineEvent::ReplayFailed { error }) => panic!("unexpected replay failure: {error}"),
                Some(EngineEvent::Finished { .. }) => panic!("game finished before the second decision"),
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                None => panic!("engine closed"),
            }
        }
    })
    .await
    .expect("live game timed out");

    let replayed = tokio::time::timeout(Duration::from_secs(20), async {
        let mut session = driver.spawn_replay(setup.clone(), recorded.clone()).unwrap();
        let mut progress = Vec::new();
        let result = loop {
            match session.next_event().await {
                Some(EngineEvent::ReplayProgress { replayed, total }) => progress.push((replayed, total)),
                Some(EngineEvent::Decision(request)) => break (request.action.seat, request.action.choices),
                Some(EngineEvent::Events { .. } | EngineEvent::TurnCompleted { .. }) => {
                    panic!("replay must not re-emit persisted events")
                }
                Some(EngineEvent::ReplayFailed { error }) => panic!("replay failed: {error}"),
                Some(EngineEvent::Finished { .. }) => panic!("replay finished before the pending decision"),
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                None => panic!("engine closed before reaching the pending decision"),
            }
        };
        assert_eq!(progress, vec![(1, 1)]);
        session.shutdown();
        result
    })
    .await
    .expect("replay timed out");
    assert_eq!(replayed, pending);

    let wrong_seat = SeatId::from_index(1 - recorded[0].seat.index());
    let mut session = driver
        .spawn_replay(
            setup,
            vec![ReplayAction {
                seat: wrong_seat,
                payload: recorded[0].payload.clone(),
                simulator_revision: recorded[0].simulator_revision,
                priority_prompt_policy: recorded[0].priority_prompt_policy,
            }],
        )
        .unwrap();
    let failure = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match session.next_event().await {
                Some(EngineEvent::ReplayFailed { error }) => return error,
                Some(EngineEvent::Decision(_)) => panic!("divergent replay should stop at the first decision"),
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                Some(EngineEvent::Events { .. } | EngineEvent::TurnCompleted { .. } | EngineEvent::ReplayProgress { .. }) => {}
                None => panic!("engine closed before reporting replay failure"),
                Some(EngineEvent::Finished { .. }) => panic!("unexpected finish"),
            }
        }
    })
    .await
    .expect("divergence timed out");
    match failure {
        MtgError::ReplayDivergence { index: 0, .. } => {}
        other => panic!("expected seat divergence, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ironsmith_shutdown_does_not_hang_on_a_pending_decision() {
    let catalog = Arc::new(CardCatalog::new(fixture_path()));
    let mut setup = plains_engine_setup(&catalog);
    setup.max_turns = 1;
    let driver = IronsmithEngine::new(catalog);
    let mut session = driver.spawn(setup).unwrap();
    let request = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match session.next_event().await {
                Some(EngineEvent::Decision(request)) => return request,
                Some(EngineEvent::Events { .. } | EngineEvent::TurnCompleted { .. } | EngineEvent::ReplayProgress { .. }) => {}
                Some(EngineEvent::ReplayFailed { error }) => panic!("replay failed: {error}"),
                Some(EngineEvent::Finished { .. }) => panic!("game finished before the decision"),
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                None => panic!("engine closed before presenting a decision"),
            }
        }
    })
    .await
    .expect("engine never presented a decision");

    let shutdown = tokio::task::spawn_blocking(move || session.shutdown());
    tokio::time::timeout(Duration::from_secs(2), shutdown)
        .await
        .expect("engine shutdown hung while a decision was pending")
        .expect("shutdown task panicked");
    drop(request);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ironsmith_skip_empty_stack_policy_replays_cleanly() {
    let catalog = Arc::new(CardCatalog::new(fixture_path()));
    let mut legacy_setup = plains_engine_setup(&catalog);
    legacy_setup.max_turns = 3;
    let mut skip_setup = legacy_setup.clone();
    skip_setup.priority_prompt_policy = PriorityPromptPolicy::SkipEmptyStackPasses;
    let driver = IronsmithEngine::new(catalog);

    let (legacy_recorded, legacy_outcome, legacy_snapshot) = tokio::time::timeout(Duration::from_secs(20), async {
        let mut session = driver.spawn(legacy_setup).unwrap();
        play_ironsmith_to_finish(&mut session, PriorityPromptPolicy::Legacy).await
    })
    .await
    .expect("legacy live game timed out");
    let (skip_recorded, skip_outcome, skip_snapshot) = tokio::time::timeout(Duration::from_secs(20), async {
        let mut session = driver.spawn(skip_setup.clone()).unwrap();
        play_ironsmith_to_finish(&mut session, PriorityPromptPolicy::SkipEmptyStackPasses).await
    })
    .await
    .expect("skip-policy live game timed out");

    assert!(
        skip_recorded.len() <= legacy_recorded.len(),
        "skip policy should not surface more prompts: legacy={}, skip={}",
        legacy_recorded.len(),
        skip_recorded.len()
    );
    assert_eq!(skip_outcome, legacy_outcome);
    assert_eq!(skip_snapshot, legacy_snapshot);

    let (replayed_outcome, replayed_snapshot, progress) = tokio::time::timeout(Duration::from_secs(20), async {
        let mut session = driver.spawn_replay(skip_setup, skip_recorded.clone()).unwrap();
        let mut progress = Vec::new();
        loop {
            match session.next_event().await {
                Some(EngineEvent::ReplayProgress { replayed, total }) => progress.push((replayed, total)),
                Some(EngineEvent::ReplayFailed { error }) => panic!("skip-policy replay failed: {error}"),
                Some(EngineEvent::Decision(_)) => panic!("replay log should cover every decision"),
                Some(EngineEvent::Events { .. } | EngineEvent::TurnCompleted { .. }) => {
                    panic!("replay must not re-emit persisted events")
                }
                Some(EngineEvent::Finished {
                    outcome,
                    snapshot,
                    events,
                }) => {
                    assert!(events.is_empty());
                    return (outcome, snapshot, progress);
                }
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                None => panic!("engine closed before finishing"),
            }
        }
    })
    .await
    .expect("skip-policy replay timed out");
    assert_eq!(replayed_outcome, skip_outcome);
    assert_eq!(replayed_snapshot, skip_snapshot);
    assert_eq!(progress.len(), skip_recorded.len());
    assert_eq!(progress.last(), Some(&(skip_recorded.len(), skip_recorded.len())));
}

#[test]
fn spawn_replay_rejects_lazy_priority_seats_on_legacy_actions() {
    let driver = IronsmithEngine::new(Arc::new(CardCatalog::new(fixture_path())));
    let setup = EngineSetup {
        seats: Vec::new(),
        seed: 7,
        max_turns: 1,
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
        lazy_priority_seats: vec![SeatId::from_index(0)],
    };
    let replay = vec![ReplayAction {
        seat: SeatId::from_index(0),
        payload: GameActionPayload::Boolean(true),
        simulator_revision: SimulatorRevision::LegacyV1,
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
    }];
    assert!(matches!(driver.spawn_replay(setup, replay), Err(MtgError::InvalidSetup(_))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ironsmith_pregame_mulligan_free_first_and_london_bottoming() {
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
                deck: deck.clone(),
            },
            PreparedSeat {
                seat: SeatId::from_index(2),
                player_name: "Carol".to_owned(),
                deck,
            },
        ],
        seed: 7,
        max_turns: 1,
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
        lazy_priority_seats: Vec::new(),
    };
    let driver = IronsmithEngine::new(catalog);
    let mut session = driver.spawn(setup).unwrap();

    // Three players: the first mulligan is free (CR 103.5c). Seat 0 mulligans
    // once and keeps at seven; seat 1 mulligans twice, bottoming one card after
    // the second mulligan, and keeps at six; seat 2 keeps.
    let mut mulligans_taken = [0usize; 3];
    let mut basis: Vec<(usize, String)> = Vec::new();
    let mut event_kinds: Vec<String> = Vec::new();
    let mut bottomed = 0usize;
    let mut pregame_done = false;
    let mut turn_snapshot_checked = false;
    let mut turn_decisions = 0usize;

    let finished = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            match session.next_event().await {
                Some(EngineEvent::Decision(request)) => match &request.action.choices {
                    GameActionChoices::Priority { actions } if actions.iter().any(|a| a.kind == "keep_opening_hand") => {
                        assert!(!pregame_done, "pregame decision after the turn loop started");
                        let seat = request.action.seat.index();
                        let expected_hand = if seat == 1 && mulligans_taken[seat] >= 2 { 6 } else { 7 };
                        assert_eq!(
                            request.snapshot.players[seat].hand.len(),
                            expected_hand,
                            "hand size reflects prior bottoming"
                        );
                        let take = match seat {
                            0 => mulligans_taken[0] < 1,
                            1 => mulligans_taken[1] < 2,
                            _ => false,
                        };
                        let kind = if take { "take_mulligan" } else { "keep_opening_hand" };
                        let index = actions
                            .iter()
                            .find(|action| action.kind == kind)
                            .unwrap_or_else(|| panic!("expected {kind} in {actions:?}"))
                            .index;
                        if take {
                            mulligans_taken[seat] += 1;
                        }
                        if kind == "keep_opening_hand" && seat == 2 {
                            pregame_done = true;
                        }
                        basis.push((seat, kind.to_owned()));
                        let accepted = request
                            .action
                            .parse_submission(GameActionPayload::Priority { action_index: index })
                            .expect("mulligan reply should match");
                        let _ = request.responder.send(accepted);
                    }
                    GameActionChoices::Objects { candidates, min, max, .. } if !pregame_done => {
                        assert_eq!(request.action.seat.index(), 1, "only the twice-mulliganing seat bottoms");
                        assert_eq!((*min, *max), (1, Some(1)), "bottom exactly one card");
                        assert_eq!(candidates.len(), 7, "candidates are the seven-card hand");
                        assert!(candidates.iter().all(|candidate| candidate.legal));
                        assert_eq!(mulligans_taken[1], 2);
                        bottomed += 1;
                        let accepted = request
                            .action
                            .parse_submission(GameActionPayload::Objects(vec![candidates[0].object_id]))
                            .expect("bottoming reply should match");
                        let _ = request.responder.send(accepted);
                    }
                    _ => {
                        if !turn_snapshot_checked {
                            turn_snapshot_checked = true;
                            // Seat 0 kept at seven then drew for turn one (no draw skip in
                            // multiplayer); seat 1 mulliganed twice and bottomed one; seat 2 kept.
                            assert_eq!(request.snapshot.players[0].hand.len(), 8);
                            assert_eq!(request.snapshot.players[1].hand.len(), 6);
                            assert_eq!(request.snapshot.players[2].hand.len(), 7);
                        }
                        turn_decisions += 1;
                        let accepted = request
                            .action
                            .parse_submission(default_reply(&request.action))
                            .expect("turn reply should match");
                        let _ = request.responder.send(accepted);
                    }
                },
                Some(EngineEvent::Events { events }) => {
                    for event in events {
                        if matches!(event.kind.as_str(), "Mulligan" | "OpeningHandKept") {
                            event_kinds.push(event.kind.clone());
                            assert_eq!(event.default_visibility(), EventVisibility::Public);
                            assert!(event.object.is_none(), "pregame events must not name hidden cards");
                            assert!(!event.summary.contains("Plains"), "summary must not leak cards");
                        } else if !pregame_done {
                            // The initial deal, shuffles, redraws, and bottoming
                            // must not publish their hidden zone changes.
                            assert_ne!(event.kind, "ZoneChange", "hidden pregame moves must not reach history");
                        }
                        assert_ne!(event.kind, "ShuffleLibrary", "pregame shuffles must not leak into turn events");
                    }
                }
                Some(EngineEvent::ReplayFailed { error }) => panic!("replay failed: {error}"),
                Some(EngineEvent::ReplayProgress { .. } | EngineEvent::TurnCompleted { .. }) => {}
                Some(EngineEvent::Finished { .. }) => return true,
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                None => return false,
            }
        }
    })
    .await
    .unwrap_or(false);

    assert!(finished, "engine did not finish before timeout");
    assert!(turn_decisions > 0, "normal turns still run after pregame");
    assert_eq!(bottomed, 1);
    assert_eq!(mulligans_taken, [1, 2, 0]);
    assert_eq!(
        basis,
        vec![
            (0, "take_mulligan".to_owned()),
            (0, "keep_opening_hand".to_owned()),
            (1, "take_mulligan".to_owned()),
            (1, "take_mulligan".to_owned()),
            (1, "keep_opening_hand".to_owned()),
            (2, "keep_opening_hand".to_owned()),
        ]
    );
    assert_eq!(
        event_kinds,
        vec![
            "Mulligan".to_owned(),
            "OpeningHandKept".to_owned(),
            "Mulligan".to_owned(),
            "Mulligan".to_owned(),
            "OpeningHandKept".to_owned(),
            "OpeningHandKept".to_owned(),
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ironsmith_pregame_mulligan_two_player_first_mulligan_is_not_free() {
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
        priority_prompt_policy: PriorityPromptPolicy::Legacy,
        lazy_priority_seats: Vec::new(),
    };
    let driver = IronsmithEngine::new(catalog);
    let mut session = driver.spawn(setup).unwrap();

    // Two-player Commander is an ordinary two-player game: the first mulligan
    // is not free (CR 103.5c / 100.1a), so seat 0 bottoms one and keeps at six.
    let mut mulligans_taken = [0usize; 2];
    let mut basis: Vec<(usize, String)> = Vec::new();
    let mut event_kinds: Vec<String> = Vec::new();
    let mut bottomed = 0usize;
    let mut pregame_done = false;
    let mut turn_snapshot_checked = false;
    let mut turn_decisions = 0usize;

    let finished = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            match session.next_event().await {
                Some(EngineEvent::Decision(request)) => match &request.action.choices {
                    GameActionChoices::Priority { actions } if actions.iter().any(|a| a.kind == "keep_opening_hand") => {
                        assert!(!pregame_done, "pregame decision after the turn loop started");
                        let seat = request.action.seat.index();
                        let expected_hand = if seat == 0 && mulligans_taken[0] >= 1 { 6 } else { 7 };
                        assert_eq!(request.snapshot.players[seat].hand.len(), expected_hand);
                        let take = seat == 0 && mulligans_taken[0] < 1;
                        let kind = if take { "take_mulligan" } else { "keep_opening_hand" };
                        let index = actions
                            .iter()
                            .find(|action| action.kind == kind)
                            .unwrap_or_else(|| panic!("expected {kind} in {actions:?}"))
                            .index;
                        if take {
                            mulligans_taken[seat] += 1;
                        }
                        if kind == "keep_opening_hand" && seat == 1 {
                            pregame_done = true;
                        }
                        basis.push((seat, kind.to_owned()));
                        let accepted = request
                            .action
                            .parse_submission(GameActionPayload::Priority { action_index: index })
                            .expect("mulligan reply should match");
                        let _ = request.responder.send(accepted);
                    }
                    GameActionChoices::Objects { candidates, min, max, .. } if !pregame_done => {
                        assert_eq!(request.action.seat.index(), 0);
                        assert_eq!((*min, *max), (1, Some(1)), "bottom exactly one card");
                        assert_eq!(candidates.len(), 7);
                        assert!(candidates.iter().all(|candidate| candidate.legal));
                        assert_eq!(mulligans_taken[0], 1);
                        bottomed += 1;
                        let accepted = request
                            .action
                            .parse_submission(GameActionPayload::Objects(vec![candidates[0].object_id]))
                            .expect("bottoming reply should match");
                        let _ = request.responder.send(accepted);
                    }
                    _ => {
                        if !turn_snapshot_checked {
                            turn_snapshot_checked = true;
                            assert_eq!(request.snapshot.players[0].hand.len(), 6);
                            assert_eq!(request.snapshot.players[1].hand.len(), 7);
                        }
                        turn_decisions += 1;
                        let accepted = request
                            .action
                            .parse_submission(default_reply(&request.action))
                            .expect("turn reply should match");
                        let _ = request.responder.send(accepted);
                    }
                },
                Some(EngineEvent::Events { events }) => {
                    for event in events {
                        if matches!(event.kind.as_str(), "Mulligan" | "OpeningHandKept") {
                            event_kinds.push(event.kind.clone());
                            assert_eq!(event.default_visibility(), EventVisibility::Public);
                            assert!(event.object.is_none(), "pregame events must not name hidden cards");
                        } else if !pregame_done {
                            assert_ne!(event.kind, "ZoneChange", "hidden pregame moves must not reach history");
                        }
                        assert_ne!(event.kind, "ShuffleLibrary", "pregame shuffles must not leak into turn events");
                    }
                }
                Some(EngineEvent::ReplayFailed { error }) => panic!("replay failed: {error}"),
                Some(EngineEvent::ReplayProgress { .. } | EngineEvent::TurnCompleted { .. }) => {}
                Some(EngineEvent::Finished { .. }) => return true,
                Some(EngineEvent::ReplaySnapshot { .. }) => {},
                Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
                None => return false,
            }
        }
    })
    .await
    .unwrap_or(false);

    assert!(finished, "engine did not finish before timeout");
    assert!(turn_decisions > 0, "normal turns still run after pregame");
    assert_eq!(bottomed, 1);
    assert_eq!(mulligans_taken, [1, 0]);
    assert_eq!(
        basis,
        vec![
            (0, "take_mulligan".to_owned()),
            (0, "keep_opening_hand".to_owned()),
            (1, "keep_opening_hand".to_owned()),
        ]
    );
    assert_eq!(
        event_kinds,
        vec![
            "Mulligan".to_owned(),
            "OpeningHandKept".to_owned(),
            "OpeningHandKept".to_owned(),
        ]
    );
}
