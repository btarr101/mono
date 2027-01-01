use std::{path::PathBuf, sync::Arc, time::Duration as StdDuration};

use agent_knights_core::{
    ActionRejection, GameActionChoices, GameActionId, GameActionPayload, GameOutcome, GameStore, InMemoryGameTimeline,
    InvalidAttackersReason, MessageNarrator, NarrationSettings, OptionView, PassUntil, PendingGameAction, PriorityActionView,
    PublicPlayerState, SeatId, TokenConfig, TokenSigner,
};
use agent_knights_game::{GameService, GameServiceConfig};
use agent_knights_mcp::{AdminAuthContext, AgentKnightsMcpServer, ToolError, dto::*};
use agent_knights_mtg::{
    CardCatalog, DeckImporter, EngineDriver, EngineOutcome, EnginePlayer, EngineSnapshot, FakeEngineDriver, FakeEngineStep,
};
use agent_knights_store::MemoryStore;
use agent_knights_thoughts::{ThoughtService, ThoughtServiceConfig};
use chrono::Duration;
use rmcp::handler::server::wrapper::Parameters;
use serde_json::{Value, json};

const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../shared/agent-knights-mtg/tests/fixtures/cards_small.json")
}

fn priority_choices(actions: &[(&str, &str)]) -> GameActionChoices {
    GameActionChoices::Priority {
        actions: actions
            .iter()
            .enumerate()
            .map(|(index, (kind, label))| PriorityActionView {
                index,
                kind: (*kind).to_owned(),
                label: (*label).to_owned(),
            })
            .collect(),
    }
}

fn test_server_with_steps(steps: Vec<FakeEngineStep>) -> (AgentKnightsMcpServer, Arc<FakeEngineDriver>) {
    let catalog = Arc::new(CardCatalog::new(fixture_path()));
    let driver = Arc::new(FakeEngineDriver::new(steps));
    let signer = TokenSigner::new(TokenConfig::new(
        "agent-knights",
        b"test-secret".to_vec(),
        Duration::seconds(3600),
    ));
    let timeline = Arc::new(InMemoryGameTimeline::new());
    let store = Arc::new(MemoryStore::new());
    let game_store: Arc<dyn GameStore> = store;
    let engine_driver: Arc<dyn EngineDriver> = driver.clone();
    let games = GameService::new(GameServiceConfig {
        token_signer: signer.clone(),
        catalog,
        importer: DeckImporter::new("agent-knights-tests").expect("importer"),
        engine_driver,
        timeline: timeline.clone(),
        game_store: Some(game_store),
        message_store: None,
        default_max_turns: 200,
        default_message_timeout: Duration::milliseconds(1_000),
        default_action_timeout: Duration::seconds(120),
    });
    let thoughts = ThoughtService::new(ThoughtServiceConfig {
        token_signer: signer,
        timeline,
        thought_store: None,
    });
    (AgentKnightsMcpServer::new(games, thoughts), driver)
}

fn snapshot_with_players(seats: usize) -> EngineSnapshot {
    EngineSnapshot {
        round: 0,
        turn: 0,
        phase: "main1".to_owned(),
        step: None,
        active_seat: Some(SeatId::from_index(0)),
        priority_seat: Some(SeatId::from_index(0)),
        players: (0..seats)
            .map(|index| EnginePlayer {
                public: PublicPlayerState {
                    seat: SeatId::from_index(index),
                    player_name: format!("Player {}", index + 1),
                    eliminated: false,
                    life: 40,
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
            })
            .collect(),
        battlefield: Vec::new(),
        stack: Vec::new(),
        combat: None,
    }
}

fn test_server() -> (AgentKnightsMcpServer, Arc<FakeEngineDriver>) {
    test_server_with_steps(vec![
        FakeEngineStep::Decision {
            action: PendingGameAction::new(
                GameActionId::new(),
                SeatId::from_index(0),
                priority_choices(&[("pass_priority", "Pass priority")]),
            ),
            snapshot: Some(snapshot_with_players(2)),
        },
        FakeEngineStep::Finish {
            outcome: EngineOutcome::Finished {
                outcome: GameOutcome::Winner {
                    seat: SeatId::from_index(0),
                    reason: "test".to_owned(),
                },
            },
            snapshot: None,
            events: Vec::new(),
        },
    ])
}

fn parse(result: Result<String, ToolError>) -> Value {
    let text = result.unwrap_or_else(|error| panic!("tool call failed: {error}"));
    toon_format::decode_default(&text).unwrap_or_else(|error| panic!("tool returned invalid TOON: {error}: {text}"))
}

fn expect_error(result: Result<String, ToolError>) -> String { result.expect_err("expected tool error").to_string() }

fn create_request(
    player_names: Option<Vec<String>>,
    base_seed: Option<u64>,
    max_turns: Option<u32>,
    table_talk: Option<TableTalkModeRequest>,
) -> CreateGameRequest {
    CreateGameRequest {
        decks: vec![DECK.to_owned(), DECK.to_owned()],
        deck_names: None,
        player_names,
        base_seed,
        max_turns,
        message_timeout_ms: Some(1_000),
        action_timeout_ms: None,
        greetings: None,
        silent_seats: None,
        table_talk,
        tts: None,
        seat_agents: None,
        lazy_priority_seats: None,
    }
}

fn request<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).expect("request JSON must deserialize")
}

fn wait_for_reply(driver: &FakeEngineDriver) -> Vec<GameActionPayload> {
    let deadline = std::time::Instant::now() + StdDuration::from_secs(1);
    loop {
        let replies = driver.replies();
        if !replies.is_empty() || std::time::Instant::now() > deadline {
            return replies;
        }
        std::thread::sleep(StdDuration::from_millis(5));
    }
}

async fn get_actions(server: &AgentKnightsMcpServer, game_id: Option<String>, seat_token: Option<String>) -> Value {
    parse(
        server
            .get_game_actions(Parameters(GetGameActionsRequest {
                game_id,
                seat_token: seat_token.unwrap_or_default(),
            }))
            .await,
    )
}

async fn wait_for_pending(server: &AgentKnightsMcpServer, game_id: Option<String>, seat_token: Option<String>) -> Value {
    let deadline = std::time::Instant::now() + StdDuration::from_secs(1);
    loop {
        let actions = get_actions(server, game_id.clone(), seat_token.clone()).await;
        if actions["state"] == "pending" || std::time::Instant::now() > deadline {
            return actions;
        }
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
}

async fn get_create_status(server: &AgentKnightsMcpServer, game_id: &str) -> Value {
    parse(
        server
            .get_create_status(
                AdminAuthContext::local(),
                Parameters(GetCreateStatusRequest {
                    game_id: game_id.to_owned(),
                }),
            )
            .await,
    )
}

async fn create_game_ready(server: &AgentKnightsMcpServer, request: CreateGameRequest) -> Value {
    let started = parse(server.create_game(AdminAuthContext::local(), Parameters(request)).await);
    let game_id = started["game_id"].as_str().expect("create game_id").to_owned();
    let deadline = std::time::Instant::now() + StdDuration::from_secs(2);
    loop {
        let status = get_create_status(server, &game_id).await;
        match status["state"].as_str().unwrap_or("") {
            "ready" => return status,
            "failed" => panic!("create failed: {status}"),
            "creating" => {}
            other => panic!("unexpected create state {other}: {status}"),
        }
        assert!(std::time::Instant::now() < deadline, "create timed out: {status}");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
}

async fn wait_for_pending_except(
    server: &AgentKnightsMcpServer,
    game_id: Option<String>,
    seat_token: Option<String>,
    previous_id: &str,
) -> Value {
    let deadline = std::time::Instant::now() + StdDuration::from_secs(1);
    loop {
        let actions = get_actions(server, game_id.clone(), seat_token.clone()).await;
        let action_id = actions["action"]["action_id"].as_str().unwrap_or_default();
        if (actions["state"] == "pending" && action_id != previous_id) || std::time::Instant::now() > deadline {
            return actions;
        }
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
}

async fn wait_for_metadata_status(server: &AgentKnightsMcpServer, game_id: &str, status: &str) -> Value {
    let deadline = std::time::Instant::now() + StdDuration::from_secs(1);
    loop {
        let metadata = parse(
            server
                .get_game(Parameters(GetGameRequest {
                    game_id: game_id.to_owned(),
                }))
                .await,
        );
        if metadata["status"] == status {
            return metadata;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "game did not reach {status}: {metadata}"
        );
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn mcp_tools_cover_the_v1_flow_and_role_boundaries() {
    let (server, driver) = test_server();

    let created = create_game_ready(
        &server,
        create_request(Some(vec!["Alice".to_owned(), "Bob".to_owned()]), Some(7), Some(2), None),
    )
    .await;
    let game_id = created["game_id"].as_str().unwrap().to_owned();
    let seat_zero = created["seat_tokens"][0].as_str().unwrap().to_owned();
    let seat_one = created["seat_tokens"][1].as_str().unwrap().to_owned();
    let spectator = created["spectator_token"].as_str().unwrap().to_owned();
    let admin = created["admin_token"].as_str().unwrap().to_owned();
    assert_eq!(created["metadata"]["status"], "running");
    assert_eq!(created["metadata"]["round"], 0);
    assert_eq!(created["metadata"]["turn"], 0);
    assert_eq!(created["metadata"]["seats"].as_array().unwrap().len(), 2);

    let listed = parse(
        server
            .list_games(Parameters(ListGamesRequest {
                offset: None,
                limit: None,
            }))
            .await,
    );
    assert_eq!(listed["total"], 1);
    assert_eq!(listed["games"][0]["game_id"], game_id.as_str());
    assert_eq!(listed["next_offset"], Value::Null);

    let metadata = parse(
        server
            .get_game(Parameters(GetGameRequest {
                game_id: game_id.clone(),
            }))
            .await,
    );
    assert_eq!(metadata["game_id"], game_id.as_str());
    assert_eq!(metadata["status"], "running");

    let public_state = parse(
        server
            .get_game_state(Parameters(GetGameStateRequest {
                game_id: Some(game_id.clone()),
                token: None,
            }))
            .await,
    );
    assert_eq!(public_state["view"], "public");
    assert_eq!(public_state["state"]["game_id"], game_id.as_str());
    assert_eq!(public_state["state"]["round"], 0);
    assert_eq!(public_state["state"]["players"].as_array().unwrap().len(), 2);

    let seat_state = parse(
        server
            .get_game_state(Parameters(GetGameStateRequest {
                game_id: Some(game_id.clone()),
                token: Some(seat_zero.clone()),
            }))
            .await,
    );
    assert_eq!(seat_state["view"], "seat");
    assert_eq!(seat_state["state"]["seat"], 0);
    assert!(seat_state["state"]["hand"].is_array());

    for token in [&spectator, &admin] {
        let full_state = parse(
            server
                .get_game_state(Parameters(GetGameStateRequest {
                    game_id: Some(game_id.clone()),
                    token: Some(token.clone()),
                }))
                .await,
        );
        assert_eq!(full_state["view"], "full");
        assert!(full_state["state"]["hidden"].is_array());
        assert_eq!(full_state["state"]["seed"], 7);
    }

    let seat_actions = wait_for_pending(&server, Some(game_id.clone()), Some(seat_zero.clone())).await;
    assert_eq!(seat_actions["state"], "pending");
    assert_eq!(seat_actions["action"]["significant"], false);
    assert!(seat_actions["action"]["submission_template"].is_object());
    assert!(seat_actions["action"]["next_step"].is_string());
    let action_id = seat_actions["action"]["action_id"].as_str().unwrap().to_owned();

    let other_actions = parse(
        server
            .get_game_actions(Parameters(GetGameActionsRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_one.clone(),
            }))
            .await,
    );
    assert_eq!(other_actions["state"], "waiting");

    let updates = parse(
        server
            .get_game_updates(Parameters(GetGameUpdatesRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                cursor: None,
                timeout_ms: Some(1_000),
            }))
            .await,
    );
    let cursor_text = updates["cursor"].as_str().expect("cursor is a decimal string");
    let cursor: u64 = cursor_text.parse().unwrap();
    assert!(updates["seat_state"].is_object());
    assert!(
        updates["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["kind"] == "game_action_pending" && event["action"]["action_id"] == action_id.as_str())
    );

    let timed_out = parse(
        server
            .get_game_updates(Parameters(GetGameUpdatesRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                cursor: Some(cursor),
                timeout_ms: Some(20),
            }))
            .await,
    );
    assert_eq!(timed_out["cursor"], serde_json::Value::String(cursor_text.to_owned()));
    assert!(timed_out["events"].as_array().unwrap().is_empty());
    assert!(timed_out["seat_state"].is_null());
    assert_eq!(timed_out["status"], "running");

    let thought = parse(
        server
            .record_thought(Parameters(RecordThoughtRequest {
                seat_token: seat_zero.clone(),
                text: "keep mana open".to_owned(),
            }))
            .await,
    );
    assert_eq!(thought["thought_id"], 1);
    assert_eq!(thought["seat"], 0);
    assert_eq!(thought["game_id"], game_id.as_str());

    let own_thoughts = parse(
        server
            .get_thoughts(Parameters(GetThoughtsRequest {
                seat_token: seat_zero.clone(),
                after: None,
                limit: Some(10),
            }))
            .await,
    );
    assert_eq!(own_thoughts["thoughts"].as_array().unwrap().len(), 1);
    assert_eq!(own_thoughts["thoughts"][0]["text"], "keep mana open");
    assert_eq!(own_thoughts["next"], Value::Null);

    let other_thoughts = parse(
        server
            .get_thoughts(Parameters(GetThoughtsRequest {
                seat_token: seat_one.clone(),
                after: None,
                limit: Some(10),
            }))
            .await,
    );
    assert!(other_thoughts["thoughts"].as_array().unwrap().is_empty());

    let public_history = parse(
        server
            .get_game_history(Parameters(GetGameHistoryRequest {
                game_id: Some(game_id.clone()),
                token: None,
                offset: None,
                limit: None,
            }))
            .await,
    );
    assert_eq!(public_history["total"], 0);

    let seat_history = parse(
        server
            .get_game_history(Parameters(GetGameHistoryRequest {
                game_id: Some(game_id.clone()),
                token: Some(seat_zero.clone()),
                offset: Some(0),
                limit: Some(1),
            }))
            .await,
    );
    assert_eq!(seat_history["total"], 1);
    assert_eq!(seat_history["events"][0]["payload"]["type"], "thought_recorded");
    assert_eq!(seat_history["events"][0]["payload"]["text"], "keep mana open");
    assert_eq!(seat_history["next_offset"], Value::Null);

    let message = parse(
        server
            .send_game_message(Parameters(SendGameMessageRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                text: "I will remember this".to_owned(),
            }))
            .await,
    );
    assert_eq!(message["message_id"], 1);
    assert_eq!(message["seat"], 0);

    let messages = parse(
        server
            .get_game_messages(Parameters(GetGameMessagesRequest {
                game_id: Some(game_id.clone()),
                token: None,
                after: None,
                limit: Some(10),
            }))
            .await,
    );
    assert_eq!(messages["messages"].as_array().unwrap().len(), 1);
    assert_eq!(messages["round"]["current_responder"], 1);
    assert_eq!(messages["next"], Value::Null);

    let message_actions = parse(
        server
            .get_game_actions(Parameters(GetGameActionsRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_one.clone(),
            }))
            .await,
    );
    assert_eq!(message_actions["state"], "message_pending");
    assert_eq!(message_actions["round"]["current_responder"], 1);
    assert_eq!(message_actions["round"]["trigger"], "manual");
    assert_eq!(message_actions["recent_messages"].as_array().unwrap().len(), 1);
    assert_eq!(message_actions["recent_messages"][0]["text"], "I will remember this");
    assert!(
        message_actions["next_step"]
            .as_str()
            .unwrap()
            .contains("I will remember this")
    );
    assert!(message_actions["submission_template"].is_object());

    let message_updates = parse(
        server
            .get_game_updates(Parameters(GetGameUpdatesRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_one.clone(),
                cursor: None,
                timeout_ms: Some(1_000),
            }))
            .await,
    );
    assert!(message_updates["seat_state"].is_object());
    let message_priority = message_updates["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["kind"] == "message_priority")
        .expect("responder should get a message_priority event");
    assert!(message_priority["next_step"].is_string());
    assert!(
        message_priority["next_step"]
            .as_str()
            .unwrap()
            .contains("I will remember this")
    );
    assert_eq!(message_priority["recent_messages"].as_array().unwrap().len(), 1);
    assert_eq!(message_priority["recent_messages"][0]["text"], "I will remember this");
    assert_eq!(message_priority["round"]["trigger"], "manual");
    assert!(message_priority["submission_template"].is_object());

    let pass_one = parse(
        server
            .pass_game_message_priority(Parameters(PassGameMessagePriorityRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_one.clone(),
            }))
            .await,
    );
    assert_eq!(pass_one["state"], "open");
    assert_eq!(pass_one["round"]["current_responder"], 0);

    let pass_zero = parse(
        server
            .pass_game_message_priority(Parameters(PassGameMessagePriorityRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
            }))
            .await,
    );
    assert_eq!(pass_zero["state"], "closed");

    let submit_request: SubmitGameActionRequest = request(json!({
        "game_id": game_id,
        "seat_token": seat_zero,
        "action_id": action_id,
        "action": { "action_index": 0 },
        "thought": "ignored pass narration"
    }));
    let submitted = parse(server.submit_game_action(Parameters(submit_request)).await);
    assert_eq!(submitted["outcome"]["action_id"], action_id.as_str());
    assert_eq!(submitted["outcome"]["seat"], 0);
    assert_eq!(submitted["view"]["view"], "seat");
    assert!(submitted["message"].is_null());
    assert_eq!(wait_for_reply(&driver), vec![GameActionPayload::Priority { action_index: 0 }]);
    let thoughts_after_pass = parse(
        server
            .get_thoughts(Parameters(GetThoughtsRequest {
                seat_token: seat_zero.clone(),
                after: None,
                limit: Some(10),
            }))
            .await,
    );
    assert_eq!(
        thoughts_after_pass["thoughts"].as_array().unwrap().len(),
        1,
        "non-significant submissions must not be journaled"
    );

    let invalid_token = expect_error(
        server
            .get_game_state(Parameters(GetGameStateRequest {
                game_id: Some(game_id.clone()),
                token: Some("not-a-jwt".to_owned()),
            }))
            .await,
    );
    assert!(invalid_token.contains("invalid token"), "{invalid_token}");

    let spectator_seat_tool = expect_error(
        server
            .get_game_actions(Parameters(GetGameActionsRequest {
                game_id: Some(game_id.clone()),
                seat_token: spectator.clone(),
            }))
            .await,
    );
    assert!(spectator_seat_tool.contains("token scope"), "{spectator_seat_tool}");

    let spectator_thought = expect_error(
        server
            .record_thought(Parameters(RecordThoughtRequest {
                seat_token: spectator,
                text: "cheat".to_owned(),
            }))
            .await,
    );
    assert!(spectator_thought.contains("token scope"), "{spectator_thought}");

    let invalid_game_id = expect_error(
        server
            .get_game(Parameters(GetGameRequest {
                game_id: "nope".to_owned(),
            }))
            .await,
    );
    assert!(invalid_game_id.contains("invalid game_id"), "{invalid_game_id}");

    let zero_limit = expect_error(
        server
            .list_games(Parameters(ListGamesRequest {
                offset: None,
                limit: Some(0),
            }))
            .await,
    );
    assert!(zero_limit.contains("limit must be greater than zero"), "{zero_limit}");
}

#[tokio::test]
async fn export_game_returns_committed_actions_and_setup() {
    let (server, _driver) = test_server();
    let created = create_game_ready(
        &server,
        create_request(
            Some(vec!["Alice".to_owned(), "Bob".to_owned()]),
            Some(7),
            Some(2),
            Some(TableTalkModeRequest::Off),
        ),
    )
    .await;
    let game_id = created["game_id"].as_str().unwrap().to_owned();
    let seat_zero = created["seat_tokens"][0].as_str().unwrap().to_owned();
    let admin = created["admin_token"].as_str().unwrap().to_owned();

    let metadata = parse(
        server
            .get_game(Parameters(GetGameRequest {
                game_id: game_id.clone(),
            }))
            .await,
    );
    assert_eq!(metadata["setup"]["table_talk"], "off");
    assert_eq!(metadata["setup"]["message_timeout_ms"], 1_000);
    assert_eq!(metadata["setup"]["deck_sources"], json!([null, null]));

    let actions = wait_for_pending(&server, Some(game_id.clone()), Some(seat_zero.clone())).await;
    let action_id = actions["action"]["action_id"].as_str().unwrap().to_owned();
    parse(
        server
            .submit_game_action(Parameters(SubmitGameActionRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                action_id,
                action: request(json!({ "action_index": 0 })),
                thought: None,
            }))
            .await,
    );
    wait_for_metadata_status(&server, &game_id, "finished").await;

    let archive = parse(
        server
            .export_game(
                AdminAuthContext::local(),
                Parameters(ExportGameRequest {
                    game_id: game_id.clone(),
                }),
            )
            .await,
    );
    assert_eq!(archive["metadata"]["status"], "finished");
    assert_eq!(archive["metadata"]["outcome"]["kind"], "winner");
    assert_eq!(archive["setup"]["table_talk"], "off");
    assert_eq!(archive["actions"].as_array().unwrap().len(), 1);
    assert_eq!(archive["actions"][0]["seat"], 0);
    assert_eq!(archive["actions"][0]["payload"]["kind"], "priority");
    assert_eq!(archive["actions"][0]["payload"]["action_index"], 0);
    assert!(archive.get("seat_tokens").is_none());
    assert!(!format!("{archive}").contains(&admin));
    assert!(!format!("{archive}").contains(&seat_zero));
}

#[tokio::test]
async fn get_game_sanitizes_file_deck_sources() {
    let (server, _driver) = test_server();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let deck_path = std::env::temp_dir().join(format!("agent-knights-mcp-deck-{}-{nanos}.txt", std::process::id()));
    std::fs::write(&deck_path, DECK).unwrap();
    let deck_path_text = deck_path.to_string_lossy().into_owned();
    let created = create_game_ready(
        &server,
        CreateGameRequest {
            decks: vec![deck_path_text.clone(), DECK.to_owned()],
            deck_names: None,
            player_names: None,
            base_seed: Some(7),
            max_turns: Some(1),
            message_timeout_ms: Some(1_000),
            action_timeout_ms: None,
            greetings: None,
            silent_seats: None,
            table_talk: Some(TableTalkModeRequest::Off),
            tts: None,
            seat_agents: None,
            lazy_priority_seats: None,
        },
    )
    .await;
    let game_id = created["game_id"].as_str().unwrap().to_owned();
    let metadata = parse(server.get_game(Parameters(GetGameRequest { game_id: game_id })).await);
    assert_eq!(metadata["setup"]["deck_sources"], json!([null, null]));
    assert!(!metadata.to_string().contains(&deck_path_text));
    let _ = std::fs::remove_file(deck_path);
}

#[tokio::test]
async fn significant_thoughts_and_redaction() {
    let (server, driver) = test_server_with_steps(vec![
        FakeEngineStep::Decision {
            action: PendingGameAction::new(
                GameActionId::new(),
                SeatId::from_index(0),
                priority_choices(&[("pass_priority", "Pass priority"), ("play_land", "Play Plains")]),
            ),
            snapshot: None,
        },
        FakeEngineStep::Finish {
            outcome: EngineOutcome::Finished {
                outcome: GameOutcome::Winner {
                    seat: SeatId::from_index(0),
                    reason: "test".to_owned(),
                },
            },
            snapshot: None,
            events: Vec::new(),
        },
    ]);

    let created = create_game_ready(
        &server,
        create_request(Some(vec!["Alice".to_owned(), "Bob".to_owned()]), Some(9), Some(2), None),
    )
    .await;
    let game_id = created["game_id"].as_str().unwrap().to_owned();
    let seat_zero = created["seat_tokens"][0].as_str().unwrap().to_owned();
    let seat_one = created["seat_tokens"][1].as_str().unwrap().to_owned();

    let metadata = parse(
        server
            .get_game(Parameters(GetGameRequest {
                game_id: game_id.clone(),
            }))
            .await,
    );
    assert_eq!(metadata["game_id"], game_id.as_str());

    let seat_state = parse(
        server
            .get_game_state(Parameters(GetGameStateRequest {
                game_id: Some(game_id.clone()),
                token: Some(seat_zero.clone()),
            }))
            .await,
    );
    assert_eq!(seat_state["view"], "seat");
    assert_eq!(seat_state["state"]["seat"], 0);

    let actions = wait_for_pending(&server, Some(game_id.clone()), Some(seat_zero.clone())).await;
    assert_eq!(actions["action"]["significant"], true);
    assert!(actions["action"]["submission_template"]["message"].is_null());
    let next_step = actions["action"]["next_step"].as_str().unwrap();
    assert!(next_step.contains("pass_until"), "{next_step}");
    assert!(!next_step.contains("message"), "{next_step}");
    let action_id = actions["action"]["action_id"].as_str().unwrap().to_owned();

    let invalid_submit = expect_error(
        server
            .submit_game_action(Parameters(SubmitGameActionRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                action_id: action_id.clone(),
                action: request(json!({ "action_index": 99 })),
                thought: Some("should not be journaled".to_owned()),
            }))
            .await,
    );
    assert!(invalid_submit.contains("not offered"), "{invalid_submit}");
    let still_pending = wait_for_pending(&server, Some(game_id.clone()), Some(seat_zero.clone())).await;
    assert_eq!(still_pending["action"]["action_id"], action_id.as_str());
    let no_thoughts = parse(
        server
            .get_thoughts(Parameters(GetThoughtsRequest {
                seat_token: seat_zero.clone(),
                after: None,
                limit: Some(10),
            }))
            .await,
    );
    assert!(no_thoughts["thoughts"].as_array().unwrap().is_empty());
    let no_messages = parse(
        server
            .get_game_messages(Parameters(GetGameMessagesRequest {
                game_id: Some(game_id.clone()),
                token: None,
                after: None,
                limit: Some(10),
            }))
            .await,
    );
    assert!(no_messages["messages"].as_array().unwrap().is_empty());

    let updates = parse(
        server
            .get_game_updates(Parameters(GetGameUpdatesRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                cursor: None,
                timeout_ms: Some(500),
            }))
            .await,
    );
    assert!(updates["seat_state"].is_object());

    let other_seat = parse(
        server
            .get_game_actions(Parameters(GetGameActionsRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_one.clone(),
            }))
            .await,
    );
    assert_eq!(other_seat["state"], "waiting");

    let missing_token = expect_error(
        server
            .get_game_actions(Parameters(GetGameActionsRequest {
                game_id: Some(game_id.clone()),
                seat_token: String::new(),
            }))
            .await,
    );
    assert!(missing_token.contains("seat_token is required"), "{missing_token}");

    let missing_thought = expect_error(
        server
            .submit_game_action(Parameters(SubmitGameActionRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                action_id: action_id.clone(),
                action: request(json!({ "action_index": 1 })),
                thought: None,
            }))
            .await,
    );
    assert!(missing_thought.contains("thought is required"), "{missing_thought}");

    let leaked_token = format!("play land with {seat_zero}");
    let token_error = expect_error(
        server
            .record_thought(Parameters(RecordThoughtRequest {
                seat_token: seat_zero.clone(),
                text: leaked_token.clone(),
            }))
            .await,
    );
    assert!(token_error.contains("tokens may not appear"), "{token_error}");

    let jwt_like = "eyJhbGciOiJIUzI1NiJ9.eyJnYW1lX2lkIjoieCJ9.c2lnbmF0dXJlMTIz";
    let jwt_error = expect_error(
        server
            .send_game_message(Parameters(SendGameMessageRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                text: format!("here is a token {jwt_like}"),
            }))
            .await,
    );
    assert!(jwt_error.contains("tokens may not appear"), "{jwt_error}");

    let submitted = parse(
        server
            .submit_game_action(Parameters(SubmitGameActionRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                action_id: action_id.clone(),
                action: request(json!({ "action_index": 1 })),
                thought: Some("Play the land to develop mana".to_owned()),
            }))
            .await,
    );
    assert_eq!(submitted["outcome"]["action_id"], action_id.as_str());
    assert_eq!(wait_for_reply(&driver), vec![GameActionPayload::Priority { action_index: 1 }]);

    let thoughts = parse(
        server
            .get_thoughts(Parameters(GetThoughtsRequest {
                seat_token: seat_zero.clone(),
                after: None,
                limit: Some(10),
            }))
            .await,
    );
    assert_eq!(thoughts["thoughts"][0]["text"], "Play the land to develop mana");

    let history = parse(
        server
            .get_game_history(Parameters(GetGameHistoryRequest {
                game_id: Some(game_id.clone()),
                token: Some(seat_zero.clone()),
                offset: None,
                limit: None,
            }))
            .await,
    );
    assert!(
        history["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["payload"]["type"] == "thought_recorded")
    );

    let token_leak_on_thought = expect_error(
        server
            .record_thought(Parameters(RecordThoughtRequest {
                seat_token: seat_one,
                text: format!("leak {seat_zero}"),
            }))
            .await,
    );
    assert!(
        token_leak_on_thought.contains("tokens may not appear"),
        "{token_leak_on_thought}"
    );
}

#[tokio::test]
async fn pass_until_and_mechanical_cost_thoughts() {
    let hybrid = PendingGameAction::new(
        GameActionId::new(),
        SeatId::from_index(0),
        GameActionChoices::Options {
            description: "Choose how to pay pip 1 of The Great Goblin".to_owned(),
            source: None,
            options: vec![
                OptionView {
                    index: 0,
                    description: "{B}".to_owned(),
                    legal: true,
                    point_cost: 1,
                    repeatable: false,
                    max_count: None,
                },
                OptionView {
                    index: 1,
                    description: "{R}".to_owned(),
                    legal: true,
                    point_cost: 1,
                    repeatable: false,
                    max_count: None,
                },
            ],
            min: 1,
            max: 1,
        },
    );
    let (server, driver) = test_server_with_steps(vec![
        FakeEngineStep::Decision {
            action: PendingGameAction::new(
                GameActionId::new(),
                SeatId::from_index(0),
                priority_choices(&[("pass_priority", "Pass priority"), ("play_land", "Play Plains")]),
            ),
            snapshot: None,
        },
        FakeEngineStep::Decision {
            action: hybrid,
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

    let created = create_game_ready(
        &server,
        create_request(Some(vec!["Alice".to_owned(), "Bob".to_owned()]), Some(9), Some(2), None),
    )
    .await;
    let game_id = created["game_id"].as_str().unwrap().to_owned();
    let seat_zero = created["seat_tokens"][0].as_str().unwrap().to_owned();

    let first = wait_for_pending(&server, Some(game_id.clone()), Some(seat_zero.clone())).await;
    let first_id = first["action"]["action_id"].as_str().unwrap().to_owned();
    let submitted = parse(
        server
            .submit_game_action(Parameters(SubmitGameActionRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                action_id: first_id.clone(),
                action: request(json!({ "kind": "pass_until", "until": "turn_end" })),
                thought: None,
            }))
            .await,
    );
    assert_eq!(submitted["outcome"]["action_id"], first_id.as_str());
    let replies = wait_for_reply(&driver);
    assert!(
        replies.contains(&GameActionPayload::PassUntil(PassUntil::TurnEnd)),
        "{replies:?}"
    );

    let second = wait_for_pending_except(&server, Some(game_id.clone()), Some(seat_zero.clone()), &first_id).await;
    assert_eq!(second["state"], "pending");
    assert_eq!(second["action"]["significant"], false);
    let second_id = second["action"]["action_id"].as_str().unwrap().to_owned();
    let submitted = parse(
        server
            .submit_game_action(Parameters(SubmitGameActionRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                action_id: second_id.clone(),
                action: request(json!({ "kind": "options", "indices": [0] })),
                thought: Some("pay black pip".to_owned()),
            }))
            .await,
    );
    assert_eq!(submitted["outcome"]["action_id"], second_id.as_str());
    let thoughts = parse(
        server
            .get_thoughts(Parameters(GetThoughtsRequest {
                seat_token: seat_zero.clone(),
                after: None,
                limit: Some(10),
            }))
            .await,
    );
    assert!(thoughts["thoughts"].as_array().unwrap().is_empty(), "{thoughts}");
    let deadline = std::time::Instant::now() + StdDuration::from_secs(1);
    while driver.replies().len() < 2 && std::time::Instant::now() < deadline {
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    assert!(driver.replies().contains(&GameActionPayload::Options(vec![0])));
}

#[tokio::test]
async fn rejected_action_returns_retry_choices_without_journaling_thought() {
    let action = PendingGameAction::new(
        GameActionId::new(),
        SeatId::from_index(0),
        priority_choices(&[("play_land", "Play land"), ("pass_priority", "Pass priority")]),
    );
    let (server, driver) = test_server_with_steps(vec![
        FakeEngineStep::DecisionRejectedOnce {
            action: action.clone(),
            snapshot: None,
            rejection: ActionRejection::InvalidAttackers {
                reason: InvalidAttackersReason::AttackRequirementsUnderSatisfied,
            },
        },
        FakeEngineStep::Finish {
            outcome: EngineOutcome::Finished {
                outcome: GameOutcome::Winner {
                    seat: SeatId::from_index(0),
                    reason: "test".to_owned(),
                },
            },
            snapshot: None,
            events: Vec::new(),
        },
    ]);
    let created = create_game_ready(
        &server,
        create_request(Some(vec!["Alice".to_owned(), "Bob".to_owned()]), Some(7), Some(2), None),
    )
    .await;
    let game_id = created["game_id"].as_str().unwrap().to_owned();
    let seat_zero = created["seat_tokens"][0].as_str().unwrap().to_owned();
    let pending = wait_for_pending(&server, Some(game_id.clone()), Some(seat_zero.clone())).await;
    let action_id = pending["action"]["action_id"].as_str().unwrap().to_owned();

    let rejected = expect_error(
        server
            .submit_game_action(Parameters(SubmitGameActionRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                action_id: action_id.clone(),
                action: request(json!({ "action_index": 0 })),
                thought: Some("rejected plan should not be journaled".to_owned()),
            }))
            .await,
    );
    assert!(rejected.contains("invalid attackers"), "{rejected}");
    assert!(rejected.contains("pending action remains open"), "{rejected}");
    assert!(rejected.contains(&action_id), "{rejected}");

    let still_pending = wait_for_pending(&server, Some(game_id.clone()), Some(seat_zero.clone())).await;
    assert_eq!(still_pending["action"]["action_id"], action_id.as_str());
    let no_thoughts = parse(
        server
            .get_thoughts(Parameters(GetThoughtsRequest {
                seat_token: seat_zero.clone(),
                after: None,
                limit: Some(10),
            }))
            .await,
    );
    assert!(no_thoughts["thoughts"].as_array().unwrap().is_empty());

    let submitted = parse(
        server
            .submit_game_action(Parameters(SubmitGameActionRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_zero.clone(),
                action_id: action_id.clone(),
                action: request(json!({ "action_index": 0 })),
                thought: Some("corrected action plan".to_owned()),
            }))
            .await,
    );
    assert_eq!(submitted["outcome"]["action_id"], action_id.as_str());
    assert_eq!(wait_for_reply(&driver), vec![GameActionPayload::Priority { action_index: 0 }]);
    let thoughts = parse(
        server
            .get_thoughts(Parameters(GetThoughtsRequest {
                seat_token: seat_zero,
                after: None,
                limit: Some(10),
            }))
            .await,
    );
    assert_eq!(thoughts["thoughts"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn seat_handles_are_compact_scoped_and_leak_checked() {
    let (server, _driver) = test_server();
    let created = create_game_ready(
        &server,
        create_request(Some(vec!["Alice".to_owned(), "Bob".to_owned()]), Some(7), Some(2), None),
    )
    .await;
    let game_id = created["game_id"].as_str().unwrap().to_owned();
    let seat_jwt = created["seat_tokens"][0].as_str().unwrap().to_owned();
    let handles = created["seat_handles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|handle| handle.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(handles.len(), 2);
    assert!(
        handles
            .iter()
            .all(|handle| (handle.starts_with("ak2.") || handle.starts_with("ak1.")) && handle.len() < 128)
    );
    assert!(handles[0].len() < seat_jwt.len());

    let thought = parse(
        server
            .record_thought(Parameters(RecordThoughtRequest {
                seat_token: handles[0].clone(),
                text: "handle-only journal".to_owned(),
            }))
            .await,
    );
    assert_eq!(thought["seat"], 0);

    let leaked = expect_error(
        server
            .record_thought(Parameters(RecordThoughtRequest {
                seat_token: handles[0].clone(),
                text: format!("do not paste {}", handles[0]),
            }))
            .await,
    );
    assert!(leaked.contains("may not appear"), "{leaked}");

    let actions = parse(
        server
            .get_game_actions(Parameters(GetGameActionsRequest {
                game_id: None,
                seat_token: handles[0].clone(),
            }))
            .await,
    );
    assert!(
        actions.get("state").is_some(),
        "seat handle alone should resolve the game: {actions}"
    );

    let jwt_actions = parse(
        server
            .get_game_actions(Parameters(GetGameActionsRequest {
                game_id: Some(game_id.clone()),
                seat_token: seat_jwt,
            }))
            .await,
    );
    assert!(jwt_actions.get("state").is_some());

    let mut corrupted = handles[0].clone();
    let last = corrupted.pop().unwrap();
    corrupted.push(if last == '0' { '1' } else { '0' });
    let error = expect_error(
        server
            .get_game_actions(Parameters(GetGameActionsRequest {
                game_id: Some(game_id.clone()),
                seat_token: corrupted,
            }))
            .await,
    );
    assert!(error.contains("invalid token"), "{error}");
    assert!(error.contains("verbatim"), "{error}");

    let second = create_game_ready(&server, create_request(None, None, None, None)).await;
    let second_handle = second["seat_handles"][0].as_str().unwrap().to_owned();
    let cross = expect_error(
        server
            .get_game_actions(Parameters(GetGameActionsRequest {
                game_id: Some(game_id),
                seat_token: second_handle,
            }))
            .await,
    );
    assert!(cross.contains("token scope"), "{cross}");
}

#[tokio::test]
async fn request_schemas_and_action_payload_shapes() {
    let schema = serde_json::to_value(schemars::schema_for!(CreateGameRequest)).unwrap();
    assert!(schema["properties"]["decks"].is_object());
    assert!(schema["properties"]["greetings"].is_object());
    assert!(schema["properties"]["silent_seats"].is_object());
    assert!(schema["properties"]["table_talk"].is_object());
    let schema = serde_json::to_value(schemars::schema_for!(SubmitGameActionRequest)).unwrap();
    assert!(schema["properties"]["action"].is_object());
    assert!(schema["properties"]["thought"].is_object());
    assert!(schema["properties"].get("message").is_none());

    let shorthand: GameActionPayloadRequest = serde_json::from_value(json!({ "action_index": 2 })).unwrap();
    assert_eq!(shorthand.into_core(), GameActionPayload::Priority { action_index: 2 });

    let pass_until: GameActionPayloadRequest =
        serde_json::from_value(json!({ "kind": "pass_until", "until": "turn_end" })).unwrap();
    assert_eq!(pass_until.into_core(), GameActionPayload::PassUntil(PassUntil::TurnEnd));

    let tagged: GameActionPayloadRequest = serde_json::from_value(json!({ "kind": "objects", "object_ids": [4, 5] })).unwrap();
    assert_eq!(
        tagged.into_core(),
        GameActionPayload::Objects(vec![
            agent_knights_core::GameObjectId::from_raw(4),
            agent_knights_core::GameObjectId::from_raw(5)
        ])
    );

    let attackers: GameActionPayloadRequest = serde_json::from_value(json!({
        "kind": "attackers",
        "attackers": [{ "creature": 9, "target": { "kind": "player", "seat": 1 } }]
    }))
    .unwrap();
    assert_eq!(
        attackers.into_core(),
        GameActionPayload::Attackers(vec![agent_knights_core::AttackerInput {
            creature: agent_knights_core::GameObjectId::from_raw(9),
            target: agent_knights_core::AttackTargetInput::Player {
                seat: SeatId::from_index(1),
            },
        }])
    );

    let auto: GameActionPayloadRequest = serde_json::from_value(json!({
        "kind": "mana_payment",
        "action": "auto",
        "source": null,
        "ability_index": null
    }))
    .unwrap();
    assert_eq!(
        auto.into_core(),
        GameActionPayload::ManaPayment(agent_knights_core::ManaPaymentInput {
            action: agent_knights_core::ManaPaymentAction::Auto,
            source: None,
            ability_index: None,
        })
    );
}

#[tokio::test]
async fn request_schemas_mark_required_fields_and_use_dedicated_types() {
    let schema = serde_json::to_value(schemars::schema_for!(GetCreateStatusRequest)).unwrap();
    assert!(schema["required"].as_array().unwrap().contains(&json!("game_id")));
    let schema = serde_json::to_value(schemars::schema_for!(GetGameRequest)).unwrap();
    assert!(schema["required"].as_array().unwrap().contains(&json!("game_id")));
    let schema = serde_json::to_value(schemars::schema_for!(GetGameActionsRequest)).unwrap();
    assert!(schema["required"].as_array().unwrap().contains(&json!("seat_token")));
    let schema = serde_json::to_value(schemars::schema_for!(RecordThoughtRequest)).unwrap();
    assert!(schema["required"].as_array().unwrap().contains(&json!("seat_token")));
}

#[tokio::test]
async fn create_failure_reports_failed_without_tokens() {
    let (server, _driver) = test_server();
    let started = parse(
        server
            .create_game(
                AdminAuthContext::local(),
                Parameters(CreateGameRequest {
                    decks: vec![DECK.to_owned()],
                    deck_names: None,
                    player_names: None,
                    base_seed: None,
                    max_turns: None,
                    message_timeout_ms: None,
                    action_timeout_ms: None,
                    greetings: None,
                    silent_seats: None,
                    table_talk: None,
                    tts: None,
                    seat_agents: None,
                    lazy_priority_seats: None,
                }),
            )
            .await,
    );
    assert_eq!(started["state"], "creating");
    let game_id = started["game_id"].as_str().unwrap().to_owned();
    let deadline = std::time::Instant::now() + StdDuration::from_secs(2);
    let failed = loop {
        let status = get_create_status(&server, &game_id).await;
        match status["state"].as_str().unwrap_or("") {
            "failed" => break status,
            "creating" => {}
            other => panic!("expected create failure, got {other}: {status}"),
        }
        assert!(std::time::Instant::now() < deadline, "create failure timed out: {status}");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    };
    assert_eq!(failed["phase"], "failed");
    assert!(failed["message"].is_string(), "{failed}");
    assert!(failed["metadata"].is_null(), "{failed}");
    assert!(failed["seat_tokens"].is_null(), "{failed}");
    assert!(failed["spectator_token"].is_null(), "{failed}");
    assert!(failed["admin_token"].is_null(), "{failed}");
}

struct RecordingNarrator {
    calls: std::sync::Mutex<Vec<(usize, String, NarrationSettings)>>,
}

impl RecordingNarrator {
    fn new() -> Self {
        Self {
            calls: std::sync::Mutex::new(Vec::new()),
        }
    }
}

#[async_trait::async_trait]
impl MessageNarrator for RecordingNarrator {
    async fn prefetch(&self, seat: SeatId, text: &str, settings: &NarrationSettings) {
        self.calls
            .lock()
            .unwrap()
            .push((seat.index(), text.to_owned(), settings.clone()));
    }
}

#[tokio::test]
async fn send_game_message_prefetches_narration_when_configured() {
    let narrator = Arc::new(RecordingNarrator::new());
    let (server, _driver) = test_server();
    let server = server.with_message_narrator(Some(narrator.clone()));
    let created = create_game_ready(&server, create_request(None, Some(7), Some(2), None)).await;
    let game_id = created["game_id"].as_str().unwrap().to_owned();
    let seat_token = created["seat_tokens"][0].as_str().unwrap().to_owned();
    parse(
        server
            .send_game_message(Parameters(SendGameMessageRequest {
                game_id: Some(game_id),
                seat_token,
                text: "hello table".to_owned(),
            }))
            .await,
    );
    assert_eq!(
        *narrator.calls.lock().unwrap(),
        vec![(0, "hello table".to_owned(), NarrationSettings::default())]
    );
}

#[tokio::test]
async fn search_cards_is_public_paginated_and_validates_filters() {
    let (server, _driver) = test_server();
    let found = parse(
        server
            .search_cards(Parameters(SearchCardsRequest {
                name: Some("isamaru".to_owned()),
                ..Default::default()
            }))
            .await,
    );
    assert_eq!(found["total"], 1);
    assert_eq!(found["offset"], 0);
    assert_eq!(found["limit"], 20);
    assert!(found.get("next_offset").is_none());
    assert_eq!(found["cards"][0]["name"], "Isamaru, Hound of Konda");
    assert_eq!(found["cards"][0]["type_line"], "Legendary Creature — Dog");
    assert_eq!(found["cards"][0]["legalities"]["commander"], "legal");

    let by_text = parse(
        server
            .search_cards(Parameters(SearchCardsRequest {
                query: Some("attack alone".to_owned()),
                ..Default::default()
            }))
            .await,
    );
    assert_eq!(by_text["total"], 1);
    assert_eq!(by_text["cards"][0]["name"], "Solitary Warden");

    let clamped = parse(
        server
            .search_cards(Parameters(SearchCardsRequest {
                type_line: Some("creature".to_owned()),
                limit: Some(500),
                ..Default::default()
            }))
            .await,
    );
    assert_eq!(clamped["limit"], 50);
    assert_eq!(clamped["cards"].as_array().unwrap().len(), 3);

    let empty = expect_error(server.search_cards(Parameters(SearchCardsRequest::default())).await);
    assert!(empty.contains("at least one filter"), "{empty}");
    let bad_color = expect_error(
        server
            .search_cards(Parameters(SearchCardsRequest {
                colors: Some(vec!["X".to_owned()]),
                ..Default::default()
            }))
            .await,
    );
    assert!(bad_color.contains("invalid colors color"), "{bad_color}");
    let bad_format = expect_error(
        server
            .search_cards(Parameters(SearchCardsRequest {
                format: Some("not-a-format".to_owned()),
                ..Default::default()
            }))
            .await,
    );
    assert!(bad_format.contains("unknown format"), "{bad_format}");
    let bad_range = expect_error(
        server
            .search_cards(Parameters(SearchCardsRequest {
                mana_value_min: Some(3.0),
                mana_value_max: Some(1.0),
                ..Default::default()
            }))
            .await,
    );
    assert!(bad_range.contains("mana_value_min"), "{bad_range}");
    let zero_limit = expect_error(
        server
            .search_cards(Parameters(SearchCardsRequest {
                name: Some("plains".to_owned()),
                limit: Some(0),
                ..Default::default()
            }))
            .await,
    );
    assert!(zero_limit.contains("limit must be greater than 0"), "{zero_limit}");
}
