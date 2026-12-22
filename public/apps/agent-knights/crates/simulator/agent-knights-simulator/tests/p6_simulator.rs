mod common;

use std::sync::Arc;

use agent_knights_core::{GameStatus, GameStore, SeatId, SeatScope, ThoughtPageRequest, TokenSigner};
use agent_knights_mtg::{FakeEngineDriver, FakeEngineStep};
use agent_knights_simulator::{Simulator, SimulatorConfig, StoreConfig};
use agent_knights_store::SqliteStore;
use chrono::Duration;
use common::{DECK, cleanup_db, priority_action, setup, simulator_config, temp_db_path, token_config};

fn fake_driver() -> Arc<FakeEngineDriver> {
    Arc::new(FakeEngineDriver::new(vec![FakeEngineStep::Decision {
        action: priority_action(SeatId::from_index(0)),
        snapshot: None,
    }]))
}

fn config(store: StoreConfig) -> SimulatorConfig { simulator_config(store, "test-secret", Duration::milliseconds(500)) }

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
    assert_eq!(created.metadata.status(), GameStatus::Running);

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
    let metadata = game.metadata();
    assert_eq!(metadata.status(), GameStatus::Aborted);
    assert_eq!(
        metadata.terminal.as_ref().and_then(agent_knights_core::GameTerminal::error),
        Some("server shutdown")
    );
}

#[tokio::test]
async fn simulator_sqlite_mode_wires_store_and_cleans_up() {
    let path = temp_db_path("simulator");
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
    let signer = TokenSigner::new(token_config("test-secret"));
    let created = simulator
        .game_service()
        .create_game(setup(vec![DECK.to_owned(), DECK.to_owned()]))
        .await
        .unwrap();
    let scope = signer.verify_seat_scope(&created.seat_tokens[0]).unwrap();
    assert_eq!(scope.game_id, created.metadata.game_id);
    simulator.shutdown();
}
