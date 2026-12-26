use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use agent_knights_agent_tools::AgentTools;
use agent_knights_agents::{
    AgentError, AgentRunStateKind, AgentSessionConfig, ChatMessage, ChatModel, ChatRequest, ChatResponse, ChatRole, FunctionCall,
    HarnessManager, IntegratedToolbox, OpenAiCompatibleConfig, OpenAiCompatibleModel, ToolCall, validate_startup_prompt,
};
use agent_knights_core::{
    GameActionChoices, GameActionId, GameOutcome, GameSetup, InMemoryGameTimeline, PendingGameAction, PriorityActionView,
    PublicPlayerState, SeatAgentKind, SeatAgentSettings, SeatId, SeatSetup, TokenConfig, TokenSigner,
};
use agent_knights_game::{GameService, GameServiceConfig};
use agent_knights_mtg::{
    CardCatalog, DeckImporter, EngineDriver, EngineOutcome, EnginePlayer, EngineSnapshot, FakeEngineDriver, FakeEngineStep,
};
use agent_knights_thoughts::{ThoughtService, ThoughtServiceConfig};
use async_trait::async_trait;
use axum::{Json, Router, extract::State, http::HeaderMap, routing::post};
use chrono::Duration as ChronoDuration;
use serde_json::{Value, json};

const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../shared/agent-knights-mtg/tests/fixtures/cards_small.json")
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

fn test_services() -> (GameService, ThoughtService, Arc<FakeEngineDriver>) {
    let catalog = Arc::new(CardCatalog::new(fixture_path()));
    let driver = Arc::new(FakeEngineDriver::new(vec![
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
    ]));
    let signer = TokenSigner::new(TokenConfig::new(
        "agent-knights",
        b"test-secret".to_vec(),
        ChronoDuration::seconds(3600),
    ));
    let timeline = Arc::new(InMemoryGameTimeline::new());
    let engine_driver: Arc<dyn EngineDriver> = driver.clone();
    let games = GameService::new(GameServiceConfig {
        token_signer: signer.clone(),
        catalog,
        importer: DeckImporter::new("agent-knights-tests").expect("importer"),
        engine_driver,
        timeline: timeline.clone(),
        game_store: None,
        message_store: None,
        default_max_turns: 200,
        default_message_timeout: ChronoDuration::seconds(10),
        default_action_timeout: ChronoDuration::seconds(120),
    });
    let thoughts = ThoughtService::new(ThoughtServiceConfig {
        token_signer: signer,
        timeline,
        thought_store: None,
    });
    (games, thoughts, driver)
}

fn setup() -> GameSetup {
    let mut seats = vec![SeatSetup::new(DECK), SeatSetup::new(DECK)];
    seats[0].agent = SeatAgentSettings {
        kind: SeatAgentKind::Integrated,
        startup_prompt: Some("Be aggressive.".to_owned()),
    };
    GameSetup {
        seats,
        base_seed: Some(7),
        max_turns: Some(2),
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

fn tool_call(id: &str, name: &str, arguments: &str) -> ToolCall {
    ToolCall {
        id: id.to_owned(),
        kind: "function".to_owned(),
        function: FunctionCall {
            name: name.to_owned(),
            arguments: arguments.to_owned(),
        },
    }
}

struct ScriptedModel {
    calls: Mutex<usize>,
}

impl ScriptedModel {
    fn new() -> Self { Self { calls: Mutex::new(0) } }

    fn call_count(&self) -> usize { *self.calls.lock().unwrap() }
}

#[async_trait]
impl ChatModel for ScriptedModel {
    async fn complete(&self, request: ChatRequest) -> Result<ChatResponse, AgentError> {
        let call = {
            let mut calls = self.calls.lock().unwrap();
            *calls += 1;
            *calls
        };
        match call {
            1 => Ok(ChatResponse {
                message: ChatMessage::assistant(None, vec![tool_call("call-1", "get_game_actions", "{}")]),
                finish_reason: Some("tool_calls".to_owned()),
            }),
            2 => {
                let tool_content = request
                    .messages
                    .iter()
                    .rev()
                    .find(|message| matches!(message.role, ChatRole::Tool))
                    .and_then(|message| message.content.clone())
                    .unwrap_or_default();
                let value: Value = toon_format::decode_default(&tool_content)
                    .unwrap_or_else(|error| panic!("invalid TOON tool result: {error}: {tool_content}"));
                assert_eq!(value["state"], "pending", "expected pending action: {tool_content}");
                let action_id = value["action"]["action_id"].as_str().expect("action id").to_owned();
                let arguments = json!({ "action_id": action_id, "action": { "action_index": 0 } }).to_string();
                Ok(ChatResponse {
                    message: ChatMessage::assistant(None, vec![tool_call("call-2", "submit_game_action", &arguments)]),
                    finish_reason: Some("tool_calls".to_owned()),
                })
            }
            _ => Ok(ChatResponse {
                message: ChatMessage::assistant(Some("Passed.".to_owned()), Vec::new()),
                finish_reason: Some("stop".to_owned()),
            }),
        }
    }
}

#[tokio::test]
async fn harness_runs_an_integrated_seat_with_tools_and_pending_action() {
    let (games, thoughts, _driver) = test_services();
    let tools = AgentTools::new(games.clone(), thoughts);
    let model = Arc::new(ScriptedModel::new());
    let harness = HarnessManager::new(games.clone(), tools, model.clone(), AgentSessionConfig::default());
    let hook_harness = harness.clone();
    games.set_game_live_hook(Some(Arc::new(move |game_id| hook_harness.on_game_live(game_id))));
    let created = games.create_game(setup()).await.unwrap();
    let game_id = created.metadata.game_id;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let statuses = loop {
        let statuses = harness.statuses(game_id);
        if statuses
            .iter()
            .any(|status| matches!(status.state, AgentRunStateKind::Stopped | AgentRunStateKind::Error))
        {
            break statuses;
        }
        if tokio::time::Instant::now() > deadline {
            panic!("agent did not stop before timeout; statuses: {statuses:?}");
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    };
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0].state, AgentRunStateKind::Stopped, "{:?}", statuses[0].message);
    assert_eq!(model.call_count(), 3);
    assert!(games.game_metadata(game_id).await.unwrap().is_terminal());
}

#[test]
fn seat_agent_settings_trim_and_limit_prompts() {
    let external = SeatAgentSettings {
        kind: SeatAgentKind::External,
        startup_prompt: Some("ignored".to_owned()),
    }
    .normalized()
    .unwrap();
    assert_eq!(external.startup_prompt, None);

    let trimmed = SeatAgentSettings {
        kind: SeatAgentKind::Integrated,
        startup_prompt: Some("  Play control.  ".to_owned()),
    }
    .normalized()
    .unwrap();
    assert_eq!(trimmed.startup_prompt.as_deref(), Some("Play control."));

    assert!(
        SeatAgentSettings {
            kind: SeatAgentKind::Integrated,
            startup_prompt: Some("x".repeat(2001)),
        }
        .normalized()
        .is_err()
    );
    assert!(
        SeatAgentSettings {
            kind: SeatAgentKind::Integrated,
            startup_prompt: Some("x".repeat(2000)),
        }
        .normalized()
        .is_ok()
    );
    assert_eq!(validate_startup_prompt(Some("   ".to_owned())).unwrap(), None);
}

#[test]
fn integrated_tool_schemas_expose_no_credentials() {
    let definitions = IntegratedToolbox::definitions();
    let names: Vec<&str> = definitions.iter().map(|tool| tool.function.name.as_str()).collect();
    for expected in [
        "get_game_state",
        "get_game_actions",
        "get_game_history",
        "get_game_messages",
        "record_thought",
        "get_thoughts",
        "send_game_message",
        "pass_game_message_priority",
        "search_cards",
        "submit_game_action",
    ] {
        assert!(names.contains(&expected), "missing tool {expected}");
    }
    let encoded = serde_json::to_string(&definitions).unwrap();
    assert!(!encoded.contains("seat_token"), "tool schemas must not expose seat_token");
    assert!(!encoded.contains("\"token\""), "tool schemas must not expose token");
    assert!(
        !encoded.contains("game_id\", \"type\": \"string\", \"description\": \"Required"),
        "{encoded}"
    );
}

async fn completion_handler(
    State(captured): State<Arc<Mutex<Option<(String, Value)>>>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Json<Value> {
    let authorization = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    *captured.lock().unwrap() = Some((authorization, body));
    Json(json!({
        "choices": [{
            "message": {
                "role": "assistant",
                "content": null,
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {
                        "name": "submit_game_action",
                        "arguments": "{\"action_id\":\"x\"}"
                    }
                }]
            },
            "finish_reason": "tool_calls"
        }]
    }))
}

#[tokio::test]
async fn deepseek_provider_sends_tools_and_parses_tool_calls() {
    let captured: Arc<Mutex<Option<(String, Value)>>> = Arc::new(Mutex::new(None));
    let app = Router::new()
        .route("/chat/completions", post(completion_handler))
        .with_state(captured.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let model =
        OpenAiCompatibleModel::new(OpenAiCompatibleConfig::deepseek("test-secret-token").with_base_url(format!("http://{addr}")))
            .unwrap();
    let response = model
        .complete(ChatRequest {
            messages: vec![ChatMessage::system("you play magic"), ChatMessage::user("act now")],
            tools: IntegratedToolbox::definitions(),
        })
        .await
        .unwrap();
    let calls = response.message.tool_calls.expect("tool calls");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].id, "call_1");
    assert_eq!(calls[0].function.name, "submit_game_action");

    let (authorization, body) = captured.lock().unwrap().clone().expect("captured request");
    assert_eq!(authorization, "Bearer test-secret-token");
    assert_eq!(body["model"], "deepseek-chat");
    assert_eq!(body["stream"], false);
    assert_eq!(body["tool_choice"], "auto");
    assert_eq!(body["messages"][0]["role"], "system");
    assert!(
        body["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["function"]["name"] == "search_cards")
    );
    server.abort();
}
