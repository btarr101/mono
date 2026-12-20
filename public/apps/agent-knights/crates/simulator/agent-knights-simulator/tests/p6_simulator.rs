use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use agent_knights_core::{
    GameActionChoices, GameActionId, GameSetup, GameStatus, GameStore, PendingGameAction, PriorityActionView, SeatId, SeatScope,
    ThoughtPageRequest, TokenConfig, TokenSigner,
};
use agent_knights_mtg::{FakeEngineDriver, FakeEngineStep};
use agent_knights_simulator::{Simulator, SimulatorConfig, StoreConfig};
use agent_knights_store::SqliteStore;
use chrono::Duration;

const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";

fn fixture_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared/agent-knights-mtg/tests/fixtures/cards_small.json")
}

fn fake_driver() -> Arc<FakeEngineDriver> {
    Arc::new(FakeEngineDriver::new(vec![FakeEngineStep::Decision {
        action: PendingGameAction::new(
            GameActionId::new(),
            SeatId::from_index(0),
            GameActionChoices::Priority {
                actions: vec![PriorityActionView {
                    index: 0,
                    kind: "pass_priority".to_owned(),
                    label: "Pass priority".to_owned(),
                }],
            },
        ),
        snapshot: None,
    }]))
}

fn token_config() -> TokenConfig { TokenConfig::new("agent-knights", b"test-secret".to_vec(), Duration::seconds(3600)) }

fn config(store: StoreConfig) -> SimulatorConfig {
    SimulatorConfig::new(fixture_path())
        .with_token_config(token_config())
        .with_store(store)
        .with_default_max_turns(5)
        .with_default_message_timeout(Duration::milliseconds(500))
}

fn temp_db_path() -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("agent-knights-simulator-{}-{nanos}.sqlite", std::process::id()))
}

fn cleanup_db(path: &Path) {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut os = path.as_os_str().to_owned();
        os.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(os));
    }
}

fn setup(decks: Vec<String>) -> GameSetup {
    GameSetup {
        decks,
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
    }
}

#[tokio::test]
async fn simulator_memory_mode_creates_game_runs_thoughts_and_shuts_down() {
    let driver = fake_driver();
    let simulator = Simulator::with_engine_driver(config(StoreConfig::Memory), driver.clone())
        .await
        .unwrap();

    let created = simulator
        .game_service()
        .create_game(setup(vec![DECK.to_owned(), DECK.to_owned()]))
        .await
        .unwrap();
    assert_eq!(created.seat_tokens.len(), 2);
    assert_eq!(created.metadata.status, GameStatus::Running);

    let journal = simulator.thought_service().journal(&created.seat_tokens[0]).unwrap();
    let thought = journal.record("watch the board".to_owned()).await.unwrap();
    assert_eq!(thought.game_id, created.metadata.game_id);
    let scope = SeatScope::new(created.metadata.game_id, SeatId::from_index(0));
    let entries = journal.entries(ThoughtPageRequest::first(10).unwrap()).await.unwrap();
    assert_eq!(entries.thoughts, vec![thought]);
    assert_eq!(scope.seat, SeatId::from_index(0));

    let games = simulator.game_service().games(Default::default()).await.unwrap();
    assert_eq!(games.total, 1);

    simulator.shutdown();
    let game = simulator.game_service().game(created.metadata.game_id).unwrap();
    let metadata = game.metadata().unwrap();
    assert_eq!(metadata.status, GameStatus::Aborted);
    assert_eq!(metadata.error.as_deref(), Some("server shutdown"));
}

#[tokio::test]
async fn simulator_sqlite_mode_wires_store_and_cleans_up() {
    let path = temp_db_path();
    let driver = fake_driver();
    let simulator = Simulator::with_engine_driver(config(StoreConfig::Sqlite(path.clone())), driver)
        .await
        .unwrap();

    let created = simulator
        .game_service()
        .create_game(setup(vec![DECK.to_owned(), DECK.to_owned()]))
        .await
        .unwrap();
    let game_id = created.metadata.game_id;
    simulator.shutdown();
    drop(simulator);

    let reopened = SqliteStore::open(&path).unwrap();
    let record = reopened.game_record(game_id).await.unwrap().expect("game record persisted");
    assert_eq!(record.metadata.game_id, game_id);

    drop(reopened);
    cleanup_db(&path);
}

#[tokio::test]
async fn simulator_uses_configured_token_signer_for_tokens() {
    let driver = fake_driver();
    let simulator = Simulator::with_engine_driver(config(StoreConfig::Memory), driver)
        .await
        .unwrap();
    let signer = TokenSigner::new(token_config());
    let created = simulator
        .game_service()
        .create_game(setup(vec![DECK.to_owned(), DECK.to_owned()]))
        .await
        .unwrap();
    let scope = signer.verify_seat_scope(&created.seat_tokens[0]).unwrap();
    assert_eq!(scope.game_id, created.metadata.game_id);
    simulator.shutdown();
}
