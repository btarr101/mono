use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use uuid::Uuid;

struct McpClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
    temp_dir: PathBuf,
}

impl McpClient {
    fn start() -> Self {
        let temp_dir = std::env::temp_dir().join(format!("mtg-mcp-smoke-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let cards_json = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("cards_small.json");
        let database_url = format!("sqlite://{}", temp_dir.join("mtg-mcp.sqlite3").display());
        let mut child = Command::new(env!("CARGO_BIN_EXE_mtg-mcp"))
            .env("MTG_MCP_DATA_DIR", &temp_dir)
            .env("MTG_MCP_CARDS_JSON", &cards_json)
            .env("DATABASE_URL", database_url)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn mtg-mcp");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            next_id: 1,
            temp_dir,
        }
    }

    fn request(&mut self, method: &str, params: Option<Value>) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let mut message = json!({"jsonrpc": "2.0", "id": id, "method": method});
        if let Some(params) = params {
            message["params"] = params;
        }
        writeln!(self.stdin, "{message}").unwrap();
        self.stdin.flush().unwrap();
        loop {
            let mut line = String::new();
            self.stdout.read_line(&mut line).unwrap();
            assert!(!line.is_empty(), "server closed stdout");
            let response: Value = serde_json::from_str(&line).unwrap();
            if response.get("id").and_then(Value::as_u64) == Some(id) {
                assert!(response.get("error").is_none(), "RPC error: {response}");
                return response["result"].clone();
            }
        }
    }

    fn notify(&mut self, method: &str) {
        writeln!(self.stdin, "{}", json!({"jsonrpc": "2.0", "method": method})).unwrap();
        self.stdin.flush().unwrap();
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.request("tools/call", Some(json!({"name": name, "arguments": arguments})));
        let content = &result["content"];
        let text = content
            .get(0)
            .and_then(|content| content.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        assert_ne!(result["isError"], Value::Bool(true), "tool {name} failed: {text}");
        serde_json::from_str(text).unwrap_or_else(|error| panic!("tool {name} returned non-JSON: {error}: {text}"))
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.temp_dir);
    }
}

#[test]
fn mcp_server_runs_simulation_and_interactive_game() {
    let mut client = McpClient::start();
    client.request(
        "initialize",
        Some(json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "mtg-mcp-smoke", "version": "0.1.0"}
        })),
    );
    client.notify("notifications/initialized");

    let tools = client.request("tools/list", Some(json!({})));
    let tool_names: Vec<_> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    for expected in ["create_game", "get_legal_actions", "take_action", "submit_decision"] {
        assert!(tool_names.contains(&expected), "missing tool {expected}: {tool_names:?}");
    }

    let deck_text = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";
    let validation = client.call("validate_deck", json!({"deck": deck_text}));
    assert_eq!(validation["valid"], true);

    let started = client.call(
        "run_simulation",
        json!({
            "decks": [deck_text, deck_text],
            "games": 1,
            "base_seed": 42,
            "max_turns": 200
        }),
    );
    let simulation_id = started["id"].as_str().unwrap().to_string();
    let deadline = Instant::now() + Duration::from_secs(30);
    let view = loop {
        let view = client.call("get_simulation", json!({"simulation_id": simulation_id}));
        if view["status"] == "completed" || view["status"] == "failed" || Instant::now() > deadline {
            break view;
        }
        sleep(Duration::from_millis(25));
    };
    assert_eq!(view["status"], "completed", "{view}");
    let game_id = view["games"][0]["id"].as_str().unwrap();
    let log = client.call("get_game_log", json!({"game_id": game_id, "offset": 0, "limit": 3}));
    assert!(log["total"].as_u64().unwrap() > 0);

    let created = client.call(
        "create_game",
        json!({
            "decks": [deck_text, deck_text],
            "player_names": ["Agent", "Opponent"],
            "controllers": ["human", "policy"],
            "base_seed": 42,
            "max_turns": 200
        }),
    );
    let interactive_id = created["game_id"].as_str().unwrap().to_string();
    assert_eq!(created["status"], "running");

    let initial_view = client.call("get_game_view", json!({"game_id": interactive_id, "seat": 0}));
    assert_eq!(initial_view["your_hand"].as_array().unwrap().len(), 7);
    assert_eq!(initial_view["players"][1]["hand_count"], 7);
    assert!(initial_view["players"][1].get("hand").is_none());

    let mut game = created;
    let mut played_land = false;
    for _ in 0..120 {
        if game["status"] != "running" {
            break;
        }
        let request_id = game["pending"]["request_id"].as_str().unwrap().to_string();
        let decision = client.call("get_legal_actions", json!({"game_id": interactive_id, "seat": 0}));
        assert_eq!(decision["request_id"], request_id.as_str());
        assert_eq!(decision["kind"], "priority");
        let actions = decision["actions"].as_array().unwrap();
        if let Some(action) = actions.iter().find(|action| action["kind"] == "play_land") {
            let _ = client.call(
                "take_action",
                json!({
                    "game_id": interactive_id,
                    "request_id": request_id,
                    "action_index": action["index"]
                }),
            );
            played_land = true;
            break;
        }
        game = client.call("pass_priority", json!({"game_id": interactive_id, "request_id": request_id}));
    }
    assert!(played_land, "agent never got a chance to play a land");

    let after_land = client.call("get_game_view", json!({"game_id": interactive_id, "seat": 0}));
    assert_eq!(after_land["your_hand"].as_array().unwrap().len(), 6);
    let games = client.call("list_games", json!({}));
    assert!(
        games
            .as_array()
            .unwrap()
            .iter()
            .any(|game| game["game_id"] == interactive_id.as_str())
    );

    let ended = client.call("end_game", json!({"game_id": interactive_id}));
    assert_eq!(ended["status"], "aborted");
    assert_eq!(ended["reason"], "ended by client");
}
