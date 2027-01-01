use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration as StdDuration,
};

use agent_knights_core::prelude::*;
use agent_knights_game::{
    CreatePhase, CreateState, CreatedGame, GameError, GameHandle, GameService, GameServiceConfig, GameSettingsPatch, SeatHandle,
    UpdateStream, Viewer,
};
use agent_knights_mtg::{
    CardCatalog, DeckImporter, EngineDriver, EngineOutcome, EnginePlayer, EngineSnapshot, FakeEngineDriver, FakeEngineStep,
    RawGameEvent,
};
use async_trait::async_trait;
use chrono::Duration;
use tokio::time::timeout;

const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";

fn fixture_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared/agent-knights-mtg/tests/fixtures/cards_small.json")
}

struct TestEnv {
    config: GameServiceConfig,
    driver: Arc<FakeEngineDriver>,
    timeline: Arc<InMemoryGameTimeline>,
}

fn test_env(steps: Vec<FakeEngineStep>, message_timeout: Duration) -> TestEnv {
    let catalog = Arc::new(CardCatalog::new(fixture_path()));
    let driver = Arc::new(FakeEngineDriver::new(steps));
    let engine_driver: Arc<dyn EngineDriver> = driver.clone();
    let timeline = Arc::new(InMemoryGameTimeline::new());
    let config = GameServiceConfig {
        token_signer: TokenSigner::new(TokenConfig::new(
            "agent-knights",
            b"test-secret".to_vec(),
            Duration::seconds(3600),
        )),
        catalog,
        importer: DeckImporter::new("agent-knights-tests").expect("importer"),
        engine_driver,
        timeline: timeline.clone(),
        game_store: None,
        message_store: None,
        default_max_turns: 200,
        default_message_timeout: message_timeout,
        default_action_timeout: Duration::seconds(120),
    };
    TestEnv {
        config,
        driver,
        timeline,
    }
}

fn service(env: TestEnv) -> GameService { GameService::new(env.config) }

async fn create_game(service: &GameService, message_timeout: Option<Duration>) -> CreatedGame {
    service
        .create_game(GameSetup {
            seats: vec![SeatSetup::new(DECK), SeatSetup::new(DECK)],
            base_seed: Some(7),
            max_turns: Some(1),
            message_timeout,
            action_timeout: None,
            table_talk: None,
            tts: None,
            priority_prompt_policy: None,
            simulator_revision: None,
            simulator_revision_segments: None,
            lazy_priority_seats: None,
        })
        .await
        .expect("create game")
}

fn priority_action(action_id: GameActionId, seat: SeatId) -> PendingGameAction {
    PendingGameAction::new(
        action_id,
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

fn object(id: u64, name: &str, zone: ZoneKind, owner: SeatId, controller: SeatId, face_down: bool) -> GameObjectView {
    GameObjectView {
        object_id: GameObjectId::from_raw(id),
        name: name.to_owned(),
        zone,
        owner,
        controller,
        tapped: false,
        face_down,
        is_commander: false,
        mana_cost: None,
        type_line: "Creature".to_owned(),
        power: Some(2),
        toughness: Some(2),
        counters: BTreeMap::new(),
        attached_to: None,
        attachments: Vec::new(),
        buffs: Vec::new(),
        command_tax: 0,
    }
}

fn secret_snapshot() -> EngineSnapshot {
    let seat0 = SeatId::from_index(0);
    let seat1 = SeatId::from_index(1);
    let alice_hand = object(1, "Alice Secret", ZoneKind::Hand, seat0, seat0, false);
    let alice_library = object(2, "Alice Top", ZoneKind::Library, seat0, seat0, false);
    let bob_hand = object(3, "Bob Secret", ZoneKind::Hand, seat1, seat1, false);
    let bob_library = object(4, "Bob Top", ZoneKind::Library, seat1, seat1, false);
    let hidden_permanent = object(10, "Hidden Permanent", ZoneKind::Battlefield, seat0, seat0, true);
    let isamaru = object(11, "Isamaru, Hound of Konda", ZoneKind::Battlefield, seat0, seat0, false);

    EngineSnapshot {
        round: 1,
        turn: 1,
        phase: "main1".to_owned(),
        step: None,
        active_seat: Some(seat0),
        priority_seat: Some(seat0),
        players: vec![
            EnginePlayer {
                public: PublicPlayerState {
                    seat: seat0,
                    player_name: "Alice".to_owned(),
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
                hand: vec![alice_hand].into(),
                library: vec![alice_library].into(),
            },
            EnginePlayer {
                public: PublicPlayerState {
                    seat: seat1,
                    player_name: "Bob".to_owned(),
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
                hand: vec![bob_hand].into(),
                library: vec![bob_library].into(),
            },
        ],
        battlefield: vec![hidden_permanent, isamaru],
        stack: Vec::new(),
        combat: None,
    }
}

async fn next_non_empty(stream: &mut UpdateStream) -> UpdateBatch {
    loop {
        let batch = timeout(StdDuration::from_secs(2), stream.next())
            .await
            .expect("update timeout")
            .expect("update stream closed");
        if !batch.events.is_empty() {
            return batch;
        }
    }
}

async fn wait_for_pending(seat: &SeatHandle) -> PendingGameAction {
    let mut stream = seat.subscribe_updates(None).unwrap();
    loop {
        let batch = stream.next().await.expect("update stream closed");
        for event in batch.events {
            if let UpdateEvent::GameActionPending(action) = event {
                return action.as_ref().clone();
            }
        }
    }
}

async fn wait_until(mut condition: impl FnMut() -> bool, message: &str) {
    let deadline = std::time::Instant::now() + StdDuration::from_secs(2);
    loop {
        if condition() {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "{message}");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
}

async fn wait_until_paused(mut condition: impl FnMut() -> bool, message: &str) {
    for _ in 0..10_000 {
        if condition() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("{message}");
}

async fn wait_for_terminal(game: &GameHandle) -> GameMetadata {
    wait_until(|| game.metadata().is_terminal(), "game did not reach a terminal state").await;
    game.metadata()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UpdateTag {
    Posted,
    Priority,
    Expired,
    Closed,
    Pending,
    Finished,
}

fn update_tag(event: &UpdateEvent) -> UpdateTag {
    match event {
        UpdateEvent::MessagePosted(_) => UpdateTag::Posted,
        UpdateEvent::MessagePriority(_) => UpdateTag::Priority,
        UpdateEvent::MessagePriorityExpired { .. } => UpdateTag::Expired,
        UpdateEvent::MessageRoundClosed { .. } => UpdateTag::Closed,
        UpdateEvent::GameActionPending(_) => UpdateTag::Pending,
        UpdateEvent::GameFinished(_) => UpdateTag::Finished,
    }
}

fn pending_action_in(events: &[UpdateEvent]) -> Option<PendingGameAction> {
    events.iter().find_map(|event| match event {
        UpdateEvent::GameActionPending(action) => Some(action.as_ref().clone()),
        UpdateEvent::MessagePosted(_)
        | UpdateEvent::MessagePriority(_)
        | UpdateEvent::MessagePriorityExpired { .. }
        | UpdateEvent::MessageRoundClosed { .. }
        | UpdateEvent::GameFinished(_) => None,
    })
}

fn message_priority_in(events: &[UpdateEvent]) -> Option<MessageRoundView> {
    events.iter().find_map(|event| match event {
        UpdateEvent::MessagePriority(view) => Some(view.as_ref().clone()),
        UpdateEvent::MessagePosted(_)
        | UpdateEvent::MessagePriorityExpired { .. }
        | UpdateEvent::MessageRoundClosed { .. }
        | UpdateEvent::GameActionPending(_)
        | UpdateEvent::GameFinished(_) => None,
    })
}

fn has_posted_text(events: &[UpdateEvent], text: &str) -> bool {
    events.iter().any(|event| match event {
        UpdateEvent::MessagePosted(message) => message.text == text,
        UpdateEvent::MessagePriority(_)
        | UpdateEvent::MessagePriorityExpired { .. }
        | UpdateEvent::MessageRoundClosed { .. }
        | UpdateEvent::GameActionPending(_)
        | UpdateEvent::GameFinished(_) => false,
    })
}

fn expect_waiting(view: GameActionsView) {
    match view {
        GameActionsView::Waiting => {}
        other => panic!("expected waiting actions, got {other:?}"),
    }
}

fn expect_eliminated(view: GameActionsView) {
    match view {
        GameActionsView::Eliminated => {}
        other => panic!("expected eliminated actions, got {other:?}"),
    }
}

fn expect_pending(view: GameActionsView, action_id: GameActionId) {
    match view {
        GameActionsView::Pending(action) if action.action_id == action_id => {}
        other => panic!("expected pending action {action_id}, got {other:?}"),
    }
}

fn expect_message_pending(view: GameActionsView) {
    match view {
        GameActionsView::MessagePending(_) => {}
        other => panic!("expected message pending actions, got {other:?}"),
    }
}

fn expect_err<T>(result: Result<T, GameError>) -> GameError {
    match result {
        Ok(_) => panic!("expected an error"),
        Err(error) => error,
    }
}

#[derive(Default)]
struct RecordingGameStore {
    actions: Mutex<Vec<CommittedGameAction>>,
    metadata_updates: Mutex<Vec<GameMetadata>>,
}

impl RecordingGameStore {
    fn actions(&self) -> Vec<CommittedGameAction> { self.actions.lock().expect("store lock").clone() }

    fn metadata_updates(&self) -> Vec<GameMetadata> { self.metadata_updates.lock().expect("store lock").clone() }
}

#[async_trait]
impl GameStore for RecordingGameStore {
    async fn save_game(&self, _record: &GameRecord) -> Result<(), CoreError> { Ok(()) }

    async fn update_game_metadata(&self, metadata: &GameMetadata) -> Result<(), CoreError> {
        self.metadata_updates.lock().expect("store lock").push(metadata.clone());
        Ok(())
    }

    async fn update_game_setup(&self, _game_id: GameId, _setup: &GameSetup) -> Result<(), CoreError> { Ok(()) }

    async fn append_game_action(&self, action: &CommittedGameAction) -> Result<(), CoreError> {
        self.actions.lock().expect("store lock").push(action.clone());
        Ok(())
    }

    async fn game_actions(&self, game_id: GameId) -> Result<Vec<CommittedGameAction>, CoreError> {
        Ok(self
            .actions()
            .into_iter()
            .filter(|action| action.game_id == game_id)
            .collect())
    }

    async fn remove_game_action(&self, game_id: GameId, action_id: GameActionId) -> Result<(), CoreError> {
        self.actions
            .lock()
            .expect("store lock")
            .retain(|action| !(action.game_id == game_id && action.action_id == action_id));
        Ok(())
    }

    async fn game_record(&self, _game_id: GameId) -> Result<Option<GameRecord>, CoreError> { Ok(None) }

    async fn games_page(&self, page: ListGamesRequest) -> Result<GameListPage, CoreError> {
        Ok(GameListPage {
            games: Vec::new(),
            total: 0,
            next_offset: next_offset(0, page.offset, page.limit),
        })
    }
}

#[tokio::test]
async fn engine_rejected_action_keeps_pending_and_can_be_corrected() {
    let action = priority_action(GameActionId::new(), SeatId::from_index(0));
    let store = Arc::new(RecordingGameStore::default());
    let mut env = test_env(
        vec![
            FakeEngineStep::DecisionRejectedOnce {
                action: action.clone(),
                snapshot: Some(secret_snapshot()),
                rejection: ActionRejection::InvalidAttackers {
                    reason: InvalidAttackersReason::AttackRequirementsUnderSatisfied,
                },
            },
            FakeEngineStep::Finish {
                outcome: EngineOutcome::Aborted {
                    error: "test finish".to_owned(),
                },
                snapshot: Some(secret_snapshot()),
                events: Vec::new(),
            },
        ],
        Duration::seconds(30),
    );
    env.config.game_store = Some(store.clone());
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let pending = wait_for_pending(&seat0).await;
    assert_eq!(pending.action_id, action.action_id);

    let rejected = seat0
        .submit_game_action(action.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap_err();
    match rejected {
        GameError::Core(CoreError::ActionRejected(ActionRejection::InvalidAttackers {
            reason: InvalidAttackersReason::AttackRequirementsUnderSatisfied,
        })) => {}
        other => panic!("expected a recoverable typed rejection, got {other:?}"),
    }
    assert_eq!(created.game.metadata().status(), GameStatus::Running);
    expect_pending(seat0.get_game_actions(), action.action_id);
    assert!(
        store.actions().is_empty(),
        "rejected action must not be committed to the game action log"
    );

    let outcome = seat0
        .submit_game_action(action.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();
    assert_eq!(outcome.action_id, action.action_id);
    assert_eq!(outcome.seat, SeatId::from_index(0));
    let committed = store.actions();
    assert_eq!(committed.len(), 1, "accepted action should be committed once");
    assert_eq!(committed[0].action_id, action.action_id);
    assert_eq!(committed[0].payload, GameActionPayload::Priority { action_index: 0 });
}

#[tokio::test]
async fn privacy_matrix_and_token_scopes() {
    let action = priority_action(GameActionId::new(), SeatId::from_index(0));
    let env = test_env(
        vec![
            FakeEngineStep::Decision {
                action: action.clone(),
                snapshot: Some(secret_snapshot()),
            },
            FakeEngineStep::Finish {
                outcome: EngineOutcome::Aborted {
                    error: "test finish".to_owned(),
                },
                snapshot: Some(secret_snapshot()),
                events: Vec::new(),
            },
        ],
        Duration::seconds(30),
    );
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();
    wait_for_pending(&seat0).await;

    let metadata_debug = format!("{:?}", created.game.metadata());
    assert!(!metadata_debug.contains("Alice Secret"));
    assert!(!metadata_debug.contains("Hidden Permanent"));

    let public = created.game.viewer(None).unwrap().state();
    match public {
        GameStateView::Public(state) => {
            assert!(state.battlefield.iter().all(|object| object.name != "Hidden Permanent"));
            assert!(state.battlefield.iter().any(|object| object.name == "Face-down permanent"));
        }
        _ => panic!("expected public view"),
    }

    let seat0_state = created.game.viewer(Some(created.seat_tokens[0].as_token())).unwrap().state();
    match seat0_state {
        GameStateView::Seat(state) => {
            assert_eq!(state.hand[0].name, "Alice Secret");
            assert!(state.hand.iter().all(|card| card.name != "Bob Secret"));
        }
        _ => panic!("expected seat view"),
    }

    let seat1_state = seat1.state();
    match seat1_state {
        GameStateView::Seat(state) => {
            assert_eq!(state.hand[0].name, "Bob Secret");
            assert!(state.hand.iter().all(|card| card.name != "Alice Secret"));
        }
        _ => panic!("expected seat view"),
    }

    for token in [created.spectator_token.as_token(), created.admin_token.as_token()] {
        let state = created.game.viewer(Some(token)).unwrap().state();
        match state {
            GameStateView::Full(state) => {
                let hand_names: Vec<String> = state
                    .hidden
                    .iter()
                    .flat_map(|hidden| hidden.hand.iter().map(|card| card.name.clone()))
                    .collect();
                assert!(hand_names.contains(&"Alice Secret".to_owned()));
                assert!(hand_names.contains(&"Bob Secret".to_owned()));
                assert!(state.pending_game_action.is_some());
            }
            _ => panic!("expected full view"),
        }
    }

    let spectator_as_seat = SeatToken::new(created.spectator_token.as_str());
    match expect_err(created.game.seat(&spectator_as_seat)) {
        GameError::Core(CoreError::WrongTokenScope) => {}
        other => panic!("expected wrong token scope, got {other:?}"),
    }

    let second = create_game(&service, None).await;
    match expect_err(second.game.viewer(Some(created.seat_tokens[0].as_token()))) {
        GameError::Core(CoreError::WrongTokenScope) => {}
        other => panic!("expected wrong token scope, got {other:?}"),
    }
    match expect_err(second.game.seat(&created.seat_tokens[0])) {
        GameError::Core(CoreError::WrongTokenScope) => {}
        other => panic!("expected wrong token scope, got {other:?}"),
    }
}

#[tokio::test]
async fn pending_action_validation_and_submission() {
    let action = priority_action(GameActionId::new(), SeatId::from_index(0));
    let env = test_env(
        vec![
            FakeEngineStep::Decision {
                action: action.clone(),
                snapshot: Some(secret_snapshot()),
            },
            FakeEngineStep::Finish {
                outcome: EngineOutcome::Aborted {
                    error: "test finish".to_owned(),
                },
                snapshot: Some(secret_snapshot()),
                events: Vec::new(),
            },
        ],
        Duration::seconds(30),
    );
    let driver = env.driver.clone();
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();
    let pending = wait_for_pending(&seat0).await;
    assert_eq!(pending.action_id, action.action_id);
    expect_waiting(seat1.get_game_actions());

    match seat1
        .submit_game_action(action.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap_err()
    {
        GameError::Core(CoreError::PendingPlayerMismatch { .. }) => {}
        other => panic!("expected pending player mismatch, got {other:?}"),
    }
    match seat0
        .submit_game_action(action.action_id, GameActionPayload::Boolean(true))
        .await
        .unwrap_err()
    {
        GameError::Core(CoreError::InvalidGameAction { .. }) => {}
        other => panic!("expected invalid game action, got {other:?}"),
    }
    match seat0
        .submit_game_action(action.action_id, GameActionPayload::Priority { action_index: 5 })
        .await
        .unwrap_err()
    {
        GameError::Core(CoreError::InvalidGameAction { .. }) => {}
        other => panic!("expected invalid game action, got {other:?}"),
    }
    assert_eq!(created.game.metadata().status(), GameStatus::Running);
    expect_pending(seat0.get_game_actions(), action.action_id);
    match seat0
        .submit_game_action(GameActionId::new(), GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap_err()
    {
        GameError::Core(CoreError::StaleGameAction(_)) => {}
        other => panic!("expected stale game action, got {other:?}"),
    }

    let outcome = seat0
        .submit_game_action(action.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();
    assert_eq!(outcome.action_id, action.action_id);
    assert_eq!(outcome.seat, SeatId::from_index(0));
    // Retrying the exact committed action is idempotent, so a client whose
    // response was dropped gets its success back instead of a stale-action error.
    let duplicate = seat0
        .submit_game_action(action.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();
    assert_eq!(duplicate, outcome);
    match seat0
        .submit_game_action(action.action_id, GameActionPayload::Boolean(true))
        .await
        .unwrap_err()
    {
        GameError::Core(CoreError::NoPendingGameAction) | GameError::Core(CoreError::GameFinished) => {}
        other => panic!("expected a mismatched retry to be rejected, got {other:?}"),
    }

    wait_until(
        || driver.replies() == vec![GameActionPayload::Priority { action_index: 0 }],
        "engine never received the committed action",
    )
    .await;
    assert_eq!(driver.replies(), vec![GameActionPayload::Priority { action_index: 0 }]);
}

#[tokio::test]
async fn retrying_a_committed_action_is_idempotent_while_a_later_action_is_pending() {
    let first = priority_action(GameActionId::new(), SeatId::from_index(0));
    let second = priority_action(GameActionId::new(), SeatId::from_index(1));
    let env = test_env(
        vec![
            FakeEngineStep::Decision {
                action: first.clone(),
                snapshot: Some(secret_snapshot()),
            },
            FakeEngineStep::Decision {
                action: second.clone(),
                snapshot: Some(secret_snapshot()),
            },
            FakeEngineStep::Finish {
                outcome: EngineOutcome::Aborted {
                    error: "test finish".to_owned(),
                },
                snapshot: Some(secret_snapshot()),
                events: Vec::new(),
            },
        ],
        Duration::seconds(30),
    );
    let driver = env.driver.clone();
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();

    let pending = wait_for_pending(&seat0).await;
    assert_eq!(pending.action_id, first.action_id);
    let outcome = seat0
        .submit_game_action(first.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();

    let next = wait_for_pending(&seat1).await;
    assert_eq!(next.action_id, second.action_id);
    let duplicate = seat0
        .submit_game_action(first.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();
    assert_eq!(duplicate, outcome);
    match seat0
        .submit_game_action(first.action_id, GameActionPayload::Boolean(true))
        .await
        .unwrap_err()
    {
        GameError::Core(CoreError::StaleGameAction(_)) => {}
        other => panic!("expected stale game action, got {other:?}"),
    }

    wait_until(
        || driver.replies() == vec![GameActionPayload::Priority { action_index: 0 }],
        "engine never received exactly the one committed action",
    )
    .await;
}

#[tokio::test]
async fn retrying_a_committed_action_after_the_game_finishes_is_idempotent() {
    let action = priority_action(GameActionId::new(), SeatId::from_index(0));
    let env = test_env(
        vec![
            FakeEngineStep::Decision {
                action: action.clone(),
                snapshot: Some(secret_snapshot()),
            },
            FakeEngineStep::Finish {
                outcome: EngineOutcome::Aborted {
                    error: "test finish".to_owned(),
                },
                snapshot: Some(secret_snapshot()),
                events: Vec::new(),
            },
        ],
        Duration::seconds(30),
    );
    let driver = env.driver.clone();
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();

    let pending = wait_for_pending(&seat0).await;
    assert_eq!(pending.action_id, action.action_id);
    let outcome = seat0
        .submit_game_action(action.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();

    wait_for_terminal(&created.game).await;
    let duplicate = seat0
        .submit_game_action(action.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();
    assert_eq!(duplicate, outcome);
    match seat0
        .submit_game_action(action.action_id, GameActionPayload::Boolean(true))
        .await
        .unwrap_err()
    {
        GameError::Core(CoreError::GameFinished) => {}
        other => panic!("expected game finished, got {other:?}"),
    }

    wait_until(
        || driver.replies() == vec![GameActionPayload::Priority { action_index: 0 }],
        "engine never received exactly the one committed action",
    )
    .await;
}

#[tokio::test]
async fn committed_action_memo_is_scoped_per_seat() {
    let seat1_first = priority_action(GameActionId::new(), SeatId::from_index(1));
    let mut steps = vec![FakeEngineStep::Decision {
        action: seat1_first.clone(),
        snapshot: Some(secret_snapshot()),
    }];
    // One more than the 32-entry per-seat memo window.
    let seat0_actions: Vec<_> = (0..33)
        .map(|_| priority_action(GameActionId::new(), SeatId::from_index(0)))
        .collect();
    for action in &seat0_actions {
        steps.push(FakeEngineStep::Decision {
            action: action.clone(),
            snapshot: Some(secret_snapshot()),
        });
    }
    let seat1_last = priority_action(GameActionId::new(), SeatId::from_index(1));
    steps.push(FakeEngineStep::Decision {
        action: seat1_last.clone(),
        snapshot: Some(secret_snapshot()),
    });

    let env = test_env(steps, Duration::seconds(30));
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();

    let pending = wait_for_pending(&seat1).await;
    assert_eq!(pending.action_id, seat1_first.action_id);
    let first_outcome = seat1
        .submit_game_action(seat1_first.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();

    for action in &seat0_actions {
        let pending = wait_for_pending(&seat0).await;
        assert_eq!(pending.action_id, action.action_id);
        seat0
            .submit_game_action(action.action_id, GameActionPayload::Priority { action_index: 0 })
            .await
            .unwrap();
    }

    let pending = wait_for_pending(&seat1).await;
    assert_eq!(pending.action_id, seat1_last.action_id);
    let duplicate = seat1
        .submit_game_action(seat1_first.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();
    assert_eq!(duplicate, first_outcome);
}

#[tokio::test]
async fn message_round_rotation_and_finish_closure() {
    let action = priority_action(GameActionId::new(), SeatId::from_index(0));
    let env = test_env(
        vec![
            FakeEngineStep::Decision {
                action: action.clone(),
                snapshot: Some(secret_snapshot()),
            },
            FakeEngineStep::Finish {
                outcome: EngineOutcome::Aborted {
                    error: "test finish".to_owned(),
                },
                snapshot: Some(secret_snapshot()),
                events: Vec::new(),
            },
        ],
        Duration::seconds(30),
    );
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();
    wait_for_pending(&seat0).await;

    let message = seat0.send_message("I will attack you".to_owned()).await.unwrap();
    assert_eq!(message.message_id, MessageId::from_raw(1));
    match seat0.send_message("again".to_owned()).await.unwrap_err() {
        GameError::Core(CoreError::NotYourMessagePriority { .. }) => {}
        other => panic!("expected not-your-message-priority, got {other:?}"),
    }

    let page = created
        .game
        .viewer(None)
        .unwrap()
        .messages(MessagePageRequest::default())
        .unwrap();
    assert_eq!(page.messages.len(), 1);
    assert_eq!(page.round.unwrap().current_responder, SeatId::from_index(1));

    let round = seat1.pass_message_priority().await.unwrap().expect("round advances");
    assert_eq!(round.current_responder, SeatId::from_index(0));
    let closed = seat0.pass_message_priority().await.unwrap();
    assert!(closed.is_none());

    let message2 = seat1.send_message("New topic".to_owned()).await.unwrap();
    assert_eq!(message2.message_id, MessageId::from_raw(2));
    let pending_message = seat0.send_message("Response".to_owned()).await.unwrap();
    assert_eq!(pending_message.message_id, MessageId::from_raw(3));

    seat0
        .submit_game_action(action.action_id, GameActionPayload::Priority { action_index: 0 })
        .await
        .unwrap();
    let metadata = wait_for_terminal(&created.game).await;
    assert_ne!(metadata.status(), GameStatus::Running);
    match seat1.send_message("too late".to_owned()).await.unwrap_err() {
        GameError::Core(CoreError::GameFinished) => {}
        other => panic!("expected game finished, got {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn action_timeout_auto_resolves_with_default() {
    let action = PendingGameAction::new(
        GameActionId::new(),
        SeatId::from_index(0),
        GameActionChoices::Priority {
            actions: vec![
                PriorityActionView {
                    index: 0,
                    kind: "cast_spell".to_owned(),
                    label: "Cast".to_owned(),
                },
                PriorityActionView {
                    index: 1,
                    kind: "pass_priority".to_owned(),
                    label: "Pass".to_owned(),
                },
            ],
        },
    );
    let mut env = test_env(
        vec![
            FakeEngineStep::Decision {
                action: action.clone(),
                snapshot: Some(secret_snapshot()),
            },
            FakeEngineStep::Finish {
                outcome: EngineOutcome::Aborted {
                    error: "test finish".to_owned(),
                },
                snapshot: Some(secret_snapshot()),
                events: Vec::new(),
            },
        ],
        Duration::seconds(30),
    );
    env.config.default_action_timeout = Duration::seconds(2);
    let driver = env.driver.clone();
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let pending = wait_for_pending(&seat0).await;
    assert_eq!(pending.action_id, action.action_id);
    assert!(pending.expires_at.is_some());

    tokio::time::advance(StdDuration::from_secs(3)).await;
    wait_until_paused(
        || driver.replies() == vec![GameActionPayload::Priority { action_index: 1 }],
        "timed-out action never auto-resolved",
    )
    .await;
    assert_eq!(driver.replies(), vec![GameActionPayload::Priority { action_index: 1 }]);
}

#[tokio::test(start_paused = true)]
async fn message_timeout_auto_passes() {
    let action = priority_action(GameActionId::new(), SeatId::from_index(0));
    let env = test_env(
        vec![FakeEngineStep::Decision {
            action,
            snapshot: Some(secret_snapshot()),
        }],
        Duration::seconds(1),
    );
    let service = service(env);
    let created = create_game(&service, Some(Duration::seconds(1))).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();
    wait_for_pending(&seat0).await;

    seat0.send_message("start".to_owned()).await.unwrap();
    tokio::time::advance(StdDuration::from_secs(2)).await;
    wait_until_paused(
        || {
            let page = created
                .game
                .viewer(None)
                .unwrap()
                .messages(MessagePageRequest::default())
                .unwrap();
            page.round
                .as_ref()
                .is_some_and(|round| round.current_responder == SeatId::from_index(0))
        },
        "message timeout never advanced the round",
    )
    .await;

    let page = created
        .game
        .viewer(None)
        .unwrap()
        .messages(MessagePageRequest::default())
        .unwrap();
    let round = page.round.expect("round still active");
    assert_eq!(round.current_responder, SeatId::from_index(0));

    match seat1.pass_message_priority().await.unwrap_err() {
        GameError::Core(CoreError::MessagePriorityExpired) => {}
        other => panic!("expected message priority expired, got {other:?}"),
    }
}

#[tokio::test]
async fn update_stream_filtering_cursors_and_bootstrap() {
    let action = priority_action(GameActionId::new(), SeatId::from_index(0));
    let env = test_env(
        vec![FakeEngineStep::Decision {
            action,
            snapshot: Some(secret_snapshot()),
        }],
        Duration::seconds(30),
    );
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();
    wait_for_pending(&seat0).await;

    let mut stream0 = seat0.subscribe_updates(None).unwrap();
    let initial = stream0.next().await.unwrap();
    assert_eq!(initial.cursor.raw(), 1);
    assert!(pending_action_in(&initial.events).is_some_and(|action| action.seat == SeatId::from_index(0)));
    assert!(initial.events.iter().all(|event| update_tag(event) != UpdateTag::Posted));

    let mut stream1 = seat1.subscribe_updates(None).unwrap();
    let bootstrap1 = stream1.next().await.unwrap();
    assert!(bootstrap1.events.is_empty());

    seat1.send_message("hi".to_owned()).await.unwrap();
    let batch1 = next_non_empty(&mut stream1).await;
    assert!(batch1.events.iter().any(|event| update_tag(event) == UpdateTag::Posted));
    assert!(batch1.events.iter().all(|event| update_tag(event) != UpdateTag::Priority));

    let mut both = seat0.subscribe_updates(None).unwrap();
    let both_batch = both.next().await.unwrap();
    assert!(
        both_batch.events.iter().all(|event| update_tag(event) != UpdateTag::Pending),
        "pending actions stay hidden while a message round is open"
    );
    assert!(both_batch.events.iter().any(|event| update_tag(event) == UpdateTag::Priority));
    drop(both);

    let batch0 = next_non_empty(&mut stream0).await;
    let cursor_before = batch0.cursor;
    let priority_view = message_priority_in(&batch0.events).expect("responder receives message priority");
    assert_eq!(priority_view.current_responder, SeatId::from_index(0));

    let mut resumed = seat0.subscribe_updates(Some(cursor_before)).unwrap();
    assert!(resumed.try_next().is_none());
    seat0.send_message("reply".to_owned()).await.unwrap();
    let resumed_batch = next_non_empty(&mut resumed).await;
    assert!(resumed_batch.cursor.raw() > cursor_before.raw());
    assert!(
        resumed_batch
            .events
            .iter()
            .any(|event| update_tag(event) == UpdateTag::Posted)
    );
    assert!(!has_posted_text(&resumed_batch.events, "hi"));
}

#[tokio::test]
async fn history_events_are_role_filtered_and_paginated() {
    let draw = RawGameEvent {
        turn: 1,
        kind: "Draw".to_owned(),
        category: agent_knights_core::HistoryEventCategory::Card,
        actor: Some(SeatId::from_index(0)),
        object: Some("Alice Secret".to_owned()),
        source: None,
        summary: "Draw: Alice Secret".to_owned(),
        amount: None,
        life: None,
    };
    let cast = RawGameEvent {
        turn: 1,
        kind: "SpellCast".to_owned(),
        category: agent_knights_core::HistoryEventCategory::Spell,
        actor: Some(SeatId::from_index(0)),
        object: Some("Isamaru, Hound of Konda".to_owned()),
        source: None,
        summary: "SpellCast: Isamaru, Hound of Konda".to_owned(),
        amount: None,
        life: None,
    };
    let env = test_env(
        vec![FakeEngineStep::Finish {
            outcome: EngineOutcome::Aborted {
                error: "done".to_owned(),
            },
            snapshot: Some(secret_snapshot()),
            events: vec![cast, draw],
        }],
        Duration::seconds(30),
    );
    let timeline = env.timeline.clone();
    let service = service(env);
    let created = create_game(&service, None).await;

    let deadline = std::time::Instant::now() + StdDuration::from_secs(2);
    loop {
        let public_page = created
            .game
            .viewer(None)
            .unwrap()
            .history(HistoryPageRequest::default())
            .await
            .unwrap();
        if public_page.total == 1 {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "public history never received the public event"
        );
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }

    let public_page = created
        .game
        .viewer(None)
        .unwrap()
        .history(HistoryPageRequest { offset: 0, limit: 10 })
        .await
        .unwrap();
    assert_eq!(public_page.total, 1);
    assert!(format!("{:?}", public_page.events).contains("Isamaru, Hound of Konda"));
    assert!(!format!("{:?}", public_page.events).contains("Alice Secret"));

    let seat0_page = created
        .game
        .viewer(Some(created.seat_tokens[0].as_token()))
        .unwrap()
        .history(HistoryPageRequest { offset: 0, limit: 10 })
        .await
        .unwrap();
    assert_eq!(seat0_page.total, 2);
    assert!(format!("{:?}", seat0_page.events).contains("Alice Secret"));

    let spectator_page = created
        .game
        .viewer(Some(created.spectator_token.as_token()))
        .unwrap()
        .history(HistoryPageRequest { offset: 0, limit: 1 })
        .await
        .unwrap();
    assert_eq!(spectator_page.total, 2);
    assert_eq!(spectator_page.events.len(), 1);
    assert_eq!(spectator_page.next_offset, Some(1));

    assert_eq!(
        timeline
            .history_page(
                created.game.game_id(),
                &HistoryPageRequest::default(),
                ViewerRole::Public,
                None
            )
            .await
            .unwrap()
            .total,
        1
    );
}

#[tokio::test]
async fn game_listing_is_paginated_newest_first() {
    let action = priority_action(GameActionId::new(), SeatId::from_index(0));
    let env = test_env(
        vec![FakeEngineStep::Decision {
            action,
            snapshot: Some(secret_snapshot()),
        }],
        Duration::seconds(30),
    );
    let service = service(env);
    let first = create_game(&service, None).await;
    let second = create_game(&service, None).await;
    let third = create_game(&service, None).await;

    let page = service.games(ListGamesRequest { offset: 0, limit: 2 }).await.unwrap();
    assert_eq!(page.total, 3);
    assert_eq!(page.games.len(), 2);
    assert_eq!(page.next_offset, Some(2));
    assert_ne!(first.game.game_id(), second.game.game_id());
    assert_ne!(second.game.game_id(), third.game.game_id());

    let rest = service.games(ListGamesRequest { offset: 2, limit: 2 }).await.unwrap();
    assert_eq!(rest.games.len(), 1);
    assert_eq!(rest.next_offset, None);
}

#[tokio::test]
async fn greetings_seed_the_board_and_silent_seats_are_skipped_in_message_rounds() {
    let action = priority_action(GameActionId::new(), SeatId::from_index(0));
    let env = test_env(
        vec![FakeEngineStep::Decision {
            action,
            snapshot: Some(secret_snapshot()),
        }],
        Duration::seconds(30),
    );
    let service = service(env);
    let created = service
        .create_game(GameSetup {
            seats: vec![
                SeatSetup {
                    greeting: Some("hello from zero".to_owned()),
                    ..SeatSetup::new(DECK)
                },
                SeatSetup {
                    greeting: Some(String::new()),
                    silent: true,
                    ..SeatSetup::new(DECK)
                },
                SeatSetup {
                    greeting: Some("hello from two".to_owned()),
                    ..SeatSetup::new(DECK)
                },
            ],
            base_seed: Some(7),
            max_turns: Some(1),
            message_timeout: None,
            action_timeout: None,
            table_talk: None,
            tts: None,
            priority_prompt_policy: None,
            simulator_revision: None,
            simulator_revision_segments: None,
            lazy_priority_seats: None,
        })
        .await
        .unwrap();
    let seats: Vec<SeatHandle> = created
        .seat_tokens
        .iter()
        .map(|token| created.game.seat(token).unwrap())
        .collect();

    let page = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    assert_eq!(page.messages.len(), 2);
    assert_eq!(page.messages[0].seat, SeatId::from_index(0));
    assert_eq!(page.messages[0].text, "hello from zero");
    assert_eq!(page.messages[1].seat, SeatId::from_index(2));
    assert_eq!(page.messages[1].round, 0);
    assert!(page.round.is_none());

    seats[0].send_message("round start".to_owned()).await.unwrap();
    let page = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    let round = page.round.expect("silent seat 1 should be skipped");
    assert_eq!(round.current_responder, SeatId::from_index(2));

    let advanced = seats[2]
        .pass_message_priority()
        .await
        .unwrap()
        .expect("round advances to seat 0");
    assert_eq!(advanced.current_responder, SeatId::from_index(0));
    assert!(
        seats[0].pass_message_priority().await.unwrap().is_none(),
        "round closes after both active seats pass"
    );

    seats[1].send_message("silent but explicit".to_owned()).await.unwrap();
    let page = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    assert_eq!(page.messages.len(), 4);
    assert_eq!(
        page.round.expect("round still opens").current_responder,
        SeatId::from_index(2)
    );
}

#[tokio::test]
async fn engine_events_append_public_history_mid_turn() {
    let cast = RawGameEvent {
        turn: 1,
        kind: "SpellCast".to_owned(),
        category: agent_knights_core::HistoryEventCategory::Spell,
        actor: Some(SeatId::from_index(0)),
        object: Some("Sol Ring".to_owned()),
        source: None,
        summary: "SpellCast: Sol Ring".to_owned(),
        amount: None,
        life: None,
    };
    let env = test_env(
        vec![
            FakeEngineStep::Events { events: vec![cast] },
            FakeEngineStep::Decision {
                action: priority_action(GameActionId::new(), SeatId::from_index(0)),
                snapshot: Some(secret_snapshot()),
            },
        ],
        Duration::seconds(30),
    );
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    wait_for_pending(&seat0).await;

    let history = created
        .game
        .viewer(None)
        .unwrap()
        .history(HistoryPageRequest { offset: 0, limit: 10 })
        .await
        .unwrap();
    assert_eq!(history.total, 1);
    assert!(format!("{:?}", history.events).contains("SpellCast: Sol Ring"));
}

#[tokio::test]
async fn table_talk_round_boundary_opens_a_message_window_with_message_pending_state() {
    let env = test_env(
        vec![
            FakeEngineStep::TurnCompleted {
                turn: 1,
                events: Vec::new(),
            },
            FakeEngineStep::TurnCompleted {
                turn: 2,
                events: Vec::new(),
            },
            FakeEngineStep::Decision {
                action: priority_action(GameActionId::new(), SeatId::from_index(1)),
                snapshot: Some(secret_snapshot()),
            },
        ],
        Duration::seconds(30),
    );
    let service = service(env);
    let created = service
        .create_game(GameSetup {
            seats: vec![SeatSetup::new(DECK), SeatSetup::new(DECK)],
            base_seed: Some(7),
            max_turns: Some(2),
            message_timeout: None,
            action_timeout: None,
            table_talk: Some(TableTalkMode::RoundBoundary),
            tts: None,
            priority_prompt_policy: None,
            simulator_revision: None,
            simulator_revision_segments: None,
            lazy_priority_seats: None,
        })
        .await
        .unwrap();
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();
    wait_for_pending(&seat1).await;

    let page = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    let round = page.round.expect("round boundary should open a message window");
    assert_eq!(round.current_responder, SeatId::from_index(0));
    assert_eq!(round.last_message_id, MessageId::from_raw(0));
    expect_message_pending(seat0.get_game_actions());
}

#[tokio::test]
async fn significant_event_table_talk_opens_after_a_significant_submission() {
    let action = PendingGameAction::new(
        GameActionId::new(),
        SeatId::from_index(0),
        GameActionChoices::Priority {
            actions: vec![
                PriorityActionView {
                    index: 0,
                    kind: "pass_priority".to_owned(),
                    label: "Pass priority".to_owned(),
                },
                PriorityActionView {
                    index: 1,
                    kind: "play_land".to_owned(),
                    label: "Play Plains".to_owned(),
                },
            ],
        },
    );
    let env = test_env(
        vec![
            FakeEngineStep::Decision {
                action: action.clone(),
                snapshot: Some(secret_snapshot()),
            },
            FakeEngineStep::Decision {
                action: priority_action(GameActionId::new(), SeatId::from_index(1)),
                snapshot: Some(secret_snapshot()),
            },
        ],
        Duration::seconds(30),
    );
    let service = service(env);
    let created = service
        .create_game(GameSetup {
            seats: vec![SeatSetup::new(DECK), SeatSetup::new(DECK)],
            base_seed: Some(7),
            max_turns: Some(1),
            message_timeout: None,
            action_timeout: None,
            table_talk: Some(TableTalkMode::SignificantEvent),
            tts: None,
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
    seat0
        .submit_game_action(action.action_id, GameActionPayload::Priority { action_index: 1 })
        .await
        .unwrap();

    wait_until(
        || {
            created
                .game
                .viewer(None)
                .unwrap()
                .messages(Default::default())
                .unwrap()
                .round
                .is_some()
        },
        "significant action did not open a message window",
    )
    .await;
    let page = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    let round = page.round.expect("significant action should open a message window");
    assert_eq!(round.current_responder, SeatId::from_index(0));
    expect_message_pending(seat0.get_game_actions());
    expect_waiting(seat1.get_game_actions());
    assert!(seat0.pass_message_priority().await.unwrap().is_some());
    assert!(seat1.pass_message_priority().await.unwrap().is_none());
    wait_for_pending(&seat1).await;
}

fn snapshot_three_seats(eliminated: usize) -> EngineSnapshot {
    let players = (0..3)
        .map(|index| {
            let seat = SeatId::from_index(index);
            EnginePlayer {
                public: PublicPlayerState {
                    seat,
                    player_name: format!("Player {index}"),
                    eliminated: index == eliminated,
                    life: if index == eliminated { 0 } else { 40 },
                    hand_size: 0,
                    library_size: 0,
                    graveyard: Vec::new(),
                    exile: Vec::new(),
                    command_zone: Vec::new(),
                    poison_counters: 0,
                    commander_damage: Vec::new(),
                },
                hand: Vec::new().into(),
                library: Vec::new().into(),
            }
        })
        .collect();
    EngineSnapshot {
        round: 1,
        turn: 1,
        phase: "main1".to_owned(),
        step: None,
        active_seat: Some(SeatId::from_index(0)),
        priority_seat: Some(SeatId::from_index(0)),
        players,
        battlefield: Vec::new(),
        stack: Vec::new(),
        combat: None,
    }
}

#[tokio::test]
async fn eliminated_seats_skip_message_rotation_but_keep_voluntary_talk() {
    let env = test_env(
        vec![FakeEngineStep::Decision {
            action: priority_action(GameActionId::new(), SeatId::from_index(0)),
            snapshot: Some(snapshot_three_seats(1)),
        }],
        Duration::seconds(30),
    );
    let service = service(env);
    let created = service.create_game(setup_three_seats()).await.unwrap();
    let seats: Vec<SeatHandle> = created
        .seat_tokens
        .iter()
        .map(|token| created.game.seat(token).unwrap())
        .collect();
    wait_for_pending(&seats[0]).await;

    seats[0].send_message("living floor".to_owned()).await.unwrap();
    let page = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    assert_eq!(
        page.round.expect("round opens for living seats").current_responder,
        SeatId::from_index(2),
        "eliminated seat 1 must be skipped"
    );
    expect_eliminated(seats[1].get_game_actions());

    seats[1].send_message("dead but talking".to_owned()).await.unwrap();
    let page = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    assert_eq!(page.messages.len(), 2);
    assert_eq!(page.round.expect("round still open").current_responder, SeatId::from_index(2));

    let next = seats[2]
        .pass_message_priority()
        .await
        .unwrap()
        .expect("advances past dead seat");
    assert_eq!(next.current_responder, SeatId::from_index(0));
    assert!(seats[0].pass_message_priority().await.unwrap().is_none());
}

#[tokio::test(start_paused = true)]
async fn table_talk_window_pauses_pending_action_deadline() {
    let action = PendingGameAction::new(
        GameActionId::new(),
        SeatId::from_index(0),
        GameActionChoices::Priority {
            actions: vec![
                PriorityActionView {
                    index: 0,
                    kind: "cast_spell".to_owned(),
                    label: "Cast".to_owned(),
                },
                PriorityActionView {
                    index: 1,
                    kind: "pass_priority".to_owned(),
                    label: "Pass".to_owned(),
                },
            ],
        },
    );
    let mut env = test_env(
        vec![
            FakeEngineStep::Decision {
                action: action.clone(),
                snapshot: Some(secret_snapshot()),
            },
            FakeEngineStep::Finish {
                outcome: EngineOutcome::Aborted {
                    error: "test finish".to_owned(),
                },
                snapshot: Some(secret_snapshot()),
                events: Vec::new(),
            },
        ],
        Duration::seconds(30),
    );
    env.config.default_action_timeout = Duration::seconds(3);
    let driver = env.driver.clone();
    let service = service(env);
    let mut setup = setup_two_seats();
    setup.message_timeout = Some(Duration::seconds(30));
    let created = service.create_game(setup).await.unwrap();
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();
    let pending = wait_for_pending(&seat0).await;
    assert!(pending.expires_at.is_some());

    let mut stream0 = seat0.subscribe_updates(None).unwrap();
    let bootstrap = stream0.next().await.unwrap();
    assert!(pending_action_in(&bootstrap.events).is_some_and(|action| action.expires_at == pending.expires_at));

    seat1.send_message("open a long talk window".to_owned()).await.unwrap();
    match seat0.get_game_actions() {
        GameActionsView::MessagePending(round) => {
            assert_eq!(round.current_responder, SeatId::from_index(0));
        }
        other => panic!("expected message priority while table talk blocks actions, got {other:?}"),
    }
    let paused_batch = next_non_empty(&mut stream0).await;
    assert!(
        pending_action_in(&paused_batch.events).is_none(),
        "the paused pending action must not be offered while table talk is open"
    );
    assert!(paused_batch.events.iter().any(|event| update_tag(event) == UpdateTag::Priority));

    match seat0
        .submit_game_action(pending.action_id, GameActionPayload::Priority { action_index: 1 })
        .await
    {
        Err(GameError::Core(CoreError::TableTalkInProgress)) => {}
        Err(other) => panic!("expected TableTalkInProgress, got {other:?}"),
        Ok(_) => panic!("game actions must be blocked while table talk is open"),
    }

    tokio::time::advance(StdDuration::from_secs(5)).await;
    assert!(driver.replies().is_empty(), "action timed out during table talk");

    // seat1 opened the floor, so seat0 is the current responder.
    let next = seat0.pass_message_priority().await.unwrap().expect("round advances");
    assert_eq!(next.current_responder, SeatId::from_index(1));
    assert!(seat1.pass_message_priority().await.unwrap().is_none(), "round closes");
    let resumed_batch = next_non_empty(&mut stream0).await;
    let resumed_deadline = pending_action_in(&resumed_batch.events)
        .and_then(|action| action.expires_at)
        .expect("clients receive the resumed deadline");
    match seat0.get_game_actions() {
        GameActionsView::Pending(action) => assert_eq!(action.expires_at, Some(resumed_deadline), "deadline resumes"),
        other => panic!("expected pending action, got {other:?}"),
    }

    tokio::time::advance(StdDuration::from_secs(2)).await;
    assert!(driver.replies().is_empty(), "full remaining budget should survive");
    tokio::time::advance(StdDuration::from_secs(2)).await;
    wait_until_paused(
        || driver.replies() == vec![GameActionPayload::Priority { action_index: 1 }],
        "resumed action never timed out",
    )
    .await;
    assert_eq!(driver.replies(), vec![GameActionPayload::Priority { action_index: 1 }]);
}

fn setup_two_seats() -> GameSetup {
    GameSetup {
        seats: vec![SeatSetup::new(DECK), SeatSetup::new(DECK)],
        base_seed: Some(7),
        max_turns: Some(1),
        message_timeout: None,
        action_timeout: None,
        table_talk: None,
        tts: None,
        priority_prompt_policy: None,
        simulator_revision: None,
        simulator_revision_segments: None,
        lazy_priority_seats: None,
    }
}

fn setup_three_seats() -> GameSetup {
    GameSetup {
        seats: vec![SeatSetup::new(DECK); 3],
        ..setup_two_seats()
    }
}

#[tokio::test]
async fn eliminated_seat_bootstrap_hides_pending_action() {
    let env = test_env(
        vec![FakeEngineStep::Decision {
            action: priority_action(GameActionId::new(), SeatId::from_index(1)),
            snapshot: Some(snapshot_three_seats(1)),
        }],
        Duration::seconds(30),
    );
    let service = service(env);
    let created = service.create_game(setup_three_seats()).await.unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();
    wait_until(
        || created.game.metadata().pending_seat == Some(SeatId::from_index(1)),
        "engine never presented the decision",
    )
    .await;

    expect_eliminated(seat1.get_game_actions());
    let bootstrap = seat1.subscribe_updates(None).unwrap().next().await.unwrap();
    assert!(
        bootstrap.events.iter().all(|event| update_tag(event) != UpdateTag::Pending),
        "eliminated seat bootstrap must not include pending actions: {:?}",
        bootstrap.events
    );
}

#[tokio::test]
async fn background_creation_reports_progress_and_tokens() {
    let service = service(test_env(Vec::new(), Duration::seconds(30)));
    let started = service.start_create_game(setup_two_seats()).await.unwrap();
    assert_eq!(started.state, CreateState::Creating);

    let deadline = std::time::Instant::now() + StdDuration::from_secs(2);
    let status = loop {
        let status = service.create_status(started.game_id).await.unwrap();
        match status.state {
            CreateState::Ready => break status,
            CreateState::Failed => panic!("create failed: {}", status.message.unwrap_or_default()),
            CreateState::Creating => {}
        }
        assert!(std::time::Instant::now() < deadline, "create timed out");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    };
    assert_eq!(status.phase, CreatePhase::Ready);
    assert_eq!(status.progress_percent, 100);
    let created = status.created.expect("ready create status carries created game");
    assert_eq!(created.metadata.game_id, started.game_id);
    assert_eq!(created.seat_tokens.len(), 2);
    assert!(service.game(started.game_id).is_ok());
}

#[tokio::test]
async fn background_creation_reports_failures() {
    let service = service(test_env(Vec::new(), Duration::seconds(30)));
    let mut setup = setup_two_seats();
    setup.seats.pop();
    let started = service.start_create_game(setup).await.unwrap();

    let deadline = std::time::Instant::now() + StdDuration::from_secs(2);
    let status = loop {
        let status = service.create_status(started.game_id).await.unwrap();
        match status.state {
            CreateState::Failed => break status,
            CreateState::Ready => panic!("create unexpectedly succeeded"),
            CreateState::Creating => {}
        }
        assert!(std::time::Instant::now() < deadline, "create timed out");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    };
    assert_eq!(status.phase, CreatePhase::Failed);
    assert!(
        status
            .message
            .as_deref()
            .unwrap_or_default()
            .contains("expected 2 to 4 decks"),
        "unexpected create failure: {status:?}"
    );
}

#[tokio::test]
async fn concurrent_message_sends_get_unique_ids_and_serialize_rounds() {
    let env = test_env(
        vec![FakeEngineStep::Decision {
            action: priority_action(GameActionId::new(), SeatId::from_index(0)),
            snapshot: Some(secret_snapshot()),
        }],
        Duration::seconds(30),
    );
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let seat1 = created.game.seat(&created.seat_tokens[1]).unwrap();
    wait_for_pending(&seat0).await;

    let (first, second) = tokio::join!(
        seat0.send_message("from seat zero".to_owned()),
        seat1.send_message("from seat one".to_owned()),
    );
    let mut ids = vec![first.unwrap().message_id.raw(), second.unwrap().message_id.raw()];
    ids.sort_unstable();
    assert_eq!(ids, vec![1, 2]);
    let page = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    assert_eq!(page.messages.len(), 2);
    assert!(page.round.is_some(), "the second message should keep a round open");
}

#[tokio::test]
async fn shutdown_emits_terminal_update_without_persisting() {
    let action = priority_action(GameActionId::new(), SeatId::from_index(0));
    let store = Arc::new(RecordingGameStore::default());
    let mut env = test_env(
        vec![FakeEngineStep::Decision {
            action,
            snapshot: Some(secret_snapshot()),
        }],
        Duration::seconds(30),
    );
    env.config.game_store = Some(store.clone());
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    wait_for_pending(&seat0).await;

    let persisted_before = store.metadata_updates().len();
    let mut stream = seat0.subscribe_updates(None).unwrap();
    let _bootstrap = stream.next().await.unwrap();
    created.game.game.shutdown();

    let batch = timeout(StdDuration::from_secs(2), stream.next())
        .await
        .expect("shutdown update timeout")
        .expect("update stream closed");
    let error = batch.events.iter().find_map(|event| match event {
        UpdateEvent::GameFinished(terminal) => terminal.error().map(str::to_owned),
        UpdateEvent::MessagePosted(_)
        | UpdateEvent::MessagePriority(_)
        | UpdateEvent::MessagePriorityExpired { .. }
        | UpdateEvent::MessageRoundClosed { .. }
        | UpdateEvent::GameActionPending(_) => None,
    });
    assert_eq!(error.as_deref(), Some("server shutdown"));
    let metadata = created.game.metadata();
    assert_eq!(metadata.status(), GameStatus::Aborted);
    assert_eq!(
        store.metadata_updates().len(),
        persisted_before,
        "shutdown must leave the stored record resumable"
    );
}

struct FailingMessageStore;

#[async_trait]
impl MessageStore for FailingMessageStore {
    async fn append_message(&self, _message: &GameMessage) -> Result<(), CoreError> {
        Err(CoreError::Storage("message store down".to_owned()))
    }

    async fn messages_for_game(&self, _game_id: GameId) -> Result<Vec<GameMessage>, CoreError> { Ok(Vec::new()) }

    async fn message_page(&self, _game_id: GameId, _page: MessagePageRequest) -> Result<MessagePage, CoreError> {
        Ok(MessagePage {
            messages: Vec::new(),
            next: None,
            round: None,
        })
    }
}

#[tokio::test]
async fn message_persistence_failure_aborts_the_game() {
    let mut env = test_env(
        vec![FakeEngineStep::Decision {
            action: priority_action(GameActionId::new(), SeatId::from_index(0)),
            snapshot: Some(secret_snapshot()),
        }],
        Duration::seconds(30),
    );
    env.config.message_store = Some(Arc::new(FailingMessageStore));
    let service = service(env);
    let created = create_game(&service, None).await;
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    wait_for_pending(&seat0).await;

    let error = seat0.send_message("will fail".to_owned()).await.unwrap_err();
    match error {
        GameError::Core(CoreError::Storage(message)) if message == "message store down" => {}
        other => panic!("expected storage error, got {other:?}"),
    }
    let metadata = created.game.metadata();
    assert_eq!(metadata.status(), GameStatus::Aborted);
    let error = metadata
        .terminal
        .as_ref()
        .and_then(GameTerminal::error)
        .expect("aborted metadata should carry an error");
    assert!(
        error.contains("failed to persist message"),
        "expected persistence failure error, got {error:?}"
    );
}

#[tokio::test]
async fn admin_settings_update_changes_runtime_and_rejects_terminal_games() {
    let env = test_env(
        vec![FakeEngineStep::Decision {
            action: priority_action(GameActionId::new(), SeatId::from_index(0)),
            snapshot: Some(secret_snapshot()),
        }],
        Duration::seconds(30),
    );
    let service = service(env);
    let created = create_game(&service, Some(Duration::seconds(30))).await;
    let admin = match created.game.viewer(Some(created.admin_token.as_token())).unwrap() {
        Viewer::Admin(admin) => admin,
        Viewer::Public(_) | Viewer::Seat(_) | Viewer::Spectator(_) => panic!("expected admin handle"),
    };

    let updated = admin
        .update_settings(GameSettingsPatch {
            table_talk: Some(TableTalkMode::TurnStart),
            message_timeout: Some(Duration::seconds(7)),
            action_timeout: Some(Duration::zero()),
            tts: Some(NarrationSettings::Enabled {
                speed: Some(1.25),
                instructions: Some("  calm  ".to_owned()),
            }),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(updated.table_talk, TableTalkMode::TurnStart);
    assert_eq!(updated.message_timeout, Duration::seconds(7));
    assert_eq!(updated.action_timeout, Duration::zero());
    assert_eq!(
        updated.tts,
        NarrationSettings::Enabled {
            speed: Some(1.25),
            instructions: Some("calm".to_owned()),
        }
    );
    assert_eq!(created.game.runtime_settings(), updated);

    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let message = seat0.send_message("hello table".to_owned()).await.unwrap();
    let page = created.game.viewer(None).unwrap().messages(Default::default()).unwrap();
    let round = page.round.expect("message should open a round");
    assert_eq!(round.expires_at, message.created_at + Duration::seconds(7));

    let bad_speed = admin
        .update_settings(GameSettingsPatch {
            tts: Some(NarrationSettings::Enabled {
                speed: Some(9.0),
                instructions: None,
            }),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert!(matches!(bad_speed, GameError::Core(CoreError::InvalidGameSetup { .. })));

    let bad_timeout = admin
        .update_settings(GameSettingsPatch {
            message_timeout: Some(Duration::zero()),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert!(matches!(bad_timeout, GameError::Core(CoreError::InvalidGameSetup { .. })));

    admin.end_game().await.unwrap();
    let finished = admin
        .update_settings(GameSettingsPatch {
            tts: Some(NarrationSettings::Disabled),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert!(matches!(finished, GameError::Core(CoreError::GameFinished)));
}
