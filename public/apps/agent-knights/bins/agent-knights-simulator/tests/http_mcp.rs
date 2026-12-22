use std::{
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use reqwest::{Client, Response, StatusCode};
use serde_json::{Value, json};

const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";
const MCP_API_KEY: &str = "smoke-mcp-key";

struct WebServer {
    child: Child,
    temp_dir: PathBuf,
    base: String,
}

impl WebServer {
    async fn start() -> Self {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("agent-knights-http-mcp-test-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = probe.local_addr().unwrap().to_string();
        drop(probe);
        let cards_json = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/shared/agent-knights-mtg/tests/fixtures/cards_small.json");
        let child = Command::new(env!("CARGO_BIN_EXE_agent-knights-simulator"))
            .args(["web", "--web-addr", &addr])
            .env("AGENT_KNIGHTS_CARDS_PATH", &cards_json)
            .env("AGENT_KNIGHTS_STORE_PATH", temp_dir.join("store.sqlite"))
            .env("AGENT_KNIGHTS_SIGNING_SECRET", "smoke-secret")
            .env("AGENT_KNIGHTS_MCP_API_KEY", MCP_API_KEY)
            .env("AGENT_KNIGHTS_USER_AGENT", "agent-knights-smoke")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn agent-knights-simulator web");

        let base = format!("http://{addr}");
        let client = Client::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(response) = client.get(format!("{base}/api/health")).send().await {
                if response.status().is_success() {
                    break;
                }
            }
            assert!(Instant::now() < deadline, "web service never became healthy");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        Self { child, temp_dir, base }
    }
}

impl Drop for WebServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.temp_dir);
    }
}

async fn rpc_payload(response: Response) -> Value {
    let status = response.status();
    assert!(
        status.is_success(),
        "HTTP {status}: {}",
        response.text().await.unwrap_or_default()
    );
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let body = response.text().await.unwrap();
    if content_type.contains("text/event-stream") {
        let data = body
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .find(|data| !data.is_empty())
            .expect("SSE response must carry a JSON-RPC payload");
        serde_json::from_str(data).unwrap()
    } else {
        serde_json::from_str(&body).unwrap()
    }
}

async fn assert_admin_denied(response: Response) {
    let payload = rpc_payload(response).await;
    let text = payload.to_string();
    assert!(
        text.contains("admin API key"),
        "expected admin API key rejection, got: {text}"
    );
}

async fn post_mcp_call(client: &Client, url: &str, session_id: &str, body: &Value, auth: Option<&str>) -> Response {
    let mut request = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("Mcp-Session-Id", session_id);
    if let Some(auth) = auth {
        request = request.header("Authorization", auth);
    }
    request.json(body).send().await.unwrap()
}

fn tool_call_body(name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {"name": name, "arguments": arguments}
    })
}

struct HttpMcp {
    client: Client,
    url: String,
    session_id: String,
    next_id: u64,
}

impl HttpMcp {
    async fn connect(base: &str) -> Self {
        let client = Client::new();
        let url = format!("{base}/mcp");
        let response = client
            .post(&url)
            .header("Authorization", format!("Bearer {MCP_API_KEY}"))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": {"name": "http-mcp-test", "version": "0.1.0"}
                }
            }))
            .send()
            .await
            .unwrap();
        let session_id = response
            .headers()
            .get("mcp-session-id")
            .and_then(|value| value.to_str().ok())
            .expect("initialize response must include a session id")
            .to_owned();
        let payload = rpc_payload(response).await;
        assert_eq!(payload["result"]["serverInfo"]["name"], "agent-knights");

        let initialized = client
            .post(&url)
            .header("Authorization", format!("Bearer {MCP_API_KEY}"))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("Mcp-Session-Id", &session_id)
            .body(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(initialized.status(), StatusCode::ACCEPTED);

        Self {
            client,
            url,
            session_id,
            next_id: 2,
        }
    }

    async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let response = self
            .client
            .post(&self.url)
            .header("Authorization", format!("Bearer {MCP_API_KEY}"))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("Mcp-Session-Id", &self.session_id)
            .json(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .send()
            .await
            .unwrap();
        let payload = rpc_payload(response).await;
        assert_eq!(payload["id"], id);
        assert!(payload.get("error").is_none(), "RPC error: {payload}");
        payload["result"].clone()
    }

    async fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let result = self
            .request("tools/call", json!({"name": name, "arguments": arguments}))
            .await;
        let text = result["content"][0]["text"].as_str().unwrap_or("");
        assert_ne!(result["isError"], Value::Bool(true), "tool {name} failed: {text}");
        toon_format::decode_default(text).unwrap_or_else(|error| panic!("tool {name} returned invalid TOON: {error}: {text}"))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn admin_mcp_tools_require_bearer_api_key() {
    let server = WebServer::start().await;
    let url = format!("{}/mcp", server.base);
    let client = Client::new();
    let initialize = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "auth-test", "version": "0.1.0"}
            }
        }))
        .send()
        .await
        .unwrap();
    assert!(initialize.status().is_success());
    let session_id = initialize
        .headers()
        .get("mcp-session-id")
        .and_then(|value| value.to_str().ok())
        .expect("initialize must return a session id")
        .to_owned();
    let _ = rpc_payload(initialize).await;
    let initialized = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("Mcp-Session-Id", &session_id)
        .body(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(initialized.status(), StatusCode::ACCEPTED);

    // Non-admin tools do not need the bearer key.
    let public = post_mcp_call(&client, &url, &session_id, &tool_call_body("list_games", json!({})), None).await;
    assert!(public.status().is_success());
    let _ = rpc_payload(public).await;

    // Admin tools require the bearer key.
    let missing = post_mcp_call(
        &client,
        &url,
        &session_id,
        &tool_call_body("create_game", json!({"decks": [DECK, DECK]})),
        None,
    )
    .await;
    assert_admin_denied(missing).await;
    let resume_missing = post_mcp_call(
        &client,
        &url,
        &session_id,
        &tool_call_body("resume_game", json!({"game_id": "00000000-0000-0000-0000-000000000000"})),
        None,
    )
    .await;
    assert_admin_denied(resume_missing).await;
    let create_status_missing = post_mcp_call(
        &client,
        &url,
        &session_id,
        &tool_call_body(
            "get_create_status",
            json!({"game_id": "00000000-0000-0000-0000-000000000000"}),
        ),
        None,
    )
    .await;
    assert_admin_denied(create_status_missing).await;
    let wrong = post_mcp_call(
        &client,
        &url,
        &session_id,
        &tool_call_body("create_game", json!({"decks": [DECK, DECK]})),
        Some("Bearer wrong-key"),
    )
    .await;
    assert_admin_denied(wrong).await;

    let auth = format!("Bearer {MCP_API_KEY}");
    let authorized = post_mcp_call(
        &client,
        &url,
        &session_id,
        &tool_call_body(
            "create_game",
            json!({
                "decks": [DECK, DECK],
                "player_names": ["Alice", "Bob"],
                "table_talk": "off",
                "max_turns": 2
            }),
        ),
        Some(&auth),
    )
    .await;
    assert!(authorized.status().is_success());
    let created = rpc_payload(authorized).await;
    assert!(created.get("error").is_none(), "create_game failed: {created}");
}

#[tokio::test(flavor = "multi_thread")]
async fn web_mode_serves_mcp_over_streamable_http() {
    let server = WebServer::start().await;
    let mut mcp = HttpMcp::connect(&server.base).await;

    let tools = mcp.request("tools/list", json!({})).await;
    let names = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 17);
    assert!(names.contains(&"create_game"));
    assert!(names.contains(&"export_game"));
    assert!(names.contains(&"get_create_status"));
    assert!(names.contains(&"submit_game_action"));

    let started = mcp
        .call_tool(
            "create_game",
            json!({
                "decks": [DECK, DECK],
                "player_names": ["Alice", "Bob"],
                "table_talk": "off",
                "max_turns": 2
            }),
        )
        .await;
    let game_id = started["game_id"].as_str().unwrap().to_owned();
    let deadline = Instant::now() + Duration::from_secs(5);
    let created = loop {
        let status = mcp.call_tool("get_create_status", json!({"game_id": game_id})).await;
        match status["state"].as_str().unwrap_or("") {
            "ready" => break status,
            "failed" => panic!("create failed: {status}"),
            "creating" => {}
            other => panic!("unexpected create state {other}: {status}"),
        }
        assert!(Instant::now() < deadline, "create timed out: {status}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(created["seat_tokens"].as_array().unwrap().len(), 2);

    let metadata = mcp.call_tool("get_game", json!({"game_id": game_id})).await;
    assert_eq!(metadata["game_id"], game_id.as_str());
    assert_eq!(metadata["seats"][0]["player_name"], "Alice");
    assert_eq!(metadata["seats"][1]["player_name"], "Bob");

    // The MCP endpoint shares the same live GameService as the browser adapter.
    let listed: Value = Client::new()
        .get(format!("{}/api/games", server.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        listed.to_string().contains(&game_id),
        "web game list missing MCP-created game: {listed}"
    );
}
