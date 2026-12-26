#![allow(dead_code)]

use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};

pub const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";

pub fn temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()))
}

pub fn wait_until(mut condition: impl FnMut() -> bool, timeout: Duration, message: &str) {
    let deadline = Instant::now() + timeout;
    loop {
        if condition() {
            return;
        }
        assert!(Instant::now() < deadline, "{message}");
        sleep(Duration::from_millis(10));
    }
}

pub async fn wait_for_health(http: &reqwest::Client, base: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(response) = http.get(format!("{base}/api/health")).send().await {
            if response.status().is_success() {
                return;
            }
        }
        assert!(Instant::now() < deadline, "web service never became healthy");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

pub fn wait_for_pending_seat(client: &mut McpClient, game_id: &str) -> Option<u64> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let metadata = client.call("get_game", json!({ "game_id": game_id }));
        if let Some(seat) = metadata["pending_seat"].as_u64() {
            return Some(seat);
        }
        if metadata["status"] != "running" {
            return None;
        }
        assert!(Instant::now() < deadline, "game never presented a pending action: {metadata}");
        sleep(Duration::from_millis(10));
    }
}

pub struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
    temp_dir: PathBuf,
    owns_temp_dir: bool,
}

impl McpClient {
    pub fn start() -> Self {
        let temp_dir = temp_dir("agent-knights-mcp-test");
        std::fs::create_dir_all(&temp_dir).unwrap();
        Self::start_in_internal(temp_dir, true)
    }

    /// Reuse an existing temp directory (and its store) across server restarts.
    pub fn start_in(temp_dir: PathBuf) -> Self {
        std::fs::create_dir_all(&temp_dir).unwrap();
        Self::start_in_internal(temp_dir, false)
    }

    /// Start the combined MCP-stdio + web-adapter mode on a free local port.
    /// Returns the client and the base HTTP URL.
    pub fn start_all() -> (Self, String) {
        let temp_dir = temp_dir("agent-knights-all-test");
        std::fs::create_dir_all(&temp_dir).unwrap();
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = probe.local_addr().unwrap().to_string();
        drop(probe);
        let cards_json = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/shared/agent-knights-mtg/tests/fixtures/cards_small.json");
        let store_path = temp_dir.join("store.sqlite");
        let child = Command::new(env!("CARGO_BIN_EXE_agent-knights-simulator"))
            .args(["all", "--web-addr", &addr])
            .env("AGENT_KNIGHTS_CARDS_PATH", &cards_json)
            .env("AGENT_KNIGHTS_STORE_PATH", &store_path)
            .env("AGENT_KNIGHTS_SIGNING_SECRET", "smoke-secret")
            .env("AGENT_KNIGHTS_MCP_API_KEY", "smoke-mcp-key")
            .env("AGENT_KNIGHTS_USER_AGENT", "agent-knights-smoke")
            .env("AGENT_KNIGHTS_ADMIN_USERNAME", "admin")
            .env("AGENT_KNIGHTS_ADMIN_PASSWORD", "secret")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn agent-knights-simulator all");
        let client = Self::from_child(child, temp_dir);
        (client, format!("http://{addr}"))
    }

    fn start_in_internal(temp_dir: PathBuf, owns_temp_dir: bool) -> Self {
        let cards_json = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/shared/agent-knights-mtg/tests/fixtures/cards_small.json");
        let store_path = temp_dir.join("store.sqlite");
        let child = Command::new(env!("CARGO_BIN_EXE_agent-knights-simulator"))
            .env("AGENT_KNIGHTS_CARDS_PATH", &cards_json)
            .env("AGENT_KNIGHTS_STORE_PATH", &store_path)
            .env("AGENT_KNIGHTS_SIGNING_SECRET", "smoke-secret")
            .env("AGENT_KNIGHTS_USER_AGENT", "agent-knights-smoke")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn agent-knights-simulator");
        let mut client = Self::from_child(child, temp_dir);
        client.owns_temp_dir = owns_temp_dir;
        client
    }

    fn from_child(mut child: Child, temp_dir: PathBuf) -> Self {
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin: Some(stdin),
            stdout,
            next_id: 1,
            temp_dir,
            owns_temp_dir: true,
        }
    }

    pub fn request(&mut self, method: &str, params: Option<Value>) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let mut message = json!({"jsonrpc": "2.0", "id": id, "method": method});
        if let Some(params) = params {
            message["params"] = params;
        }
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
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

    pub fn notify(&mut self, method: &str) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "method": method})).unwrap();
        stdin.flush().unwrap();
    }

    pub fn initialize(&mut self) -> Value {
        let result = self.request(
            "initialize",
            Some(json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "agent-knights-smoke", "version": "0.1.0"}
            })),
        );
        self.notify("notifications/initialized");
        result
    }

    pub fn create_game_wait(&mut self, arguments: Value) -> Value {
        let started = self.call("create_game", arguments);
        let game_id = started["game_id"].as_str().expect("create game_id").to_owned();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = self.call("get_create_status", json!({ "game_id": game_id }));
            match status["state"].as_str().unwrap_or("") {
                "ready" => return status,
                "failed" => panic!("create failed: {status}"),
                "creating" => {}
                other => panic!("unexpected create state {other}: {status}"),
            }
            assert!(Instant::now() < deadline, "create timed out: {status}");
            sleep(Duration::from_millis(10));
        }
    }

    pub fn call(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.request("tools/call", Some(json!({"name": name, "arguments": arguments})));
        let content = &result["content"];
        let text = content
            .get(0)
            .and_then(|content| content.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        assert_ne!(result["isError"], Value::Bool(true), "tool {name} failed: {text}");
        toon_format::decode_default(text).unwrap_or_else(|error| panic!("tool {name} returned invalid TOON: {error}: {text}"))
    }

    pub fn call_error(&mut self, name: &str, arguments: Value) -> String {
        let result = self.request("tools/call", Some(json!({"name": name, "arguments": arguments})));
        assert_eq!(
            result["isError"],
            Value::Bool(true),
            "tool {name} should have failed: {result}"
        );
        result["content"]
            .get(0)
            .and_then(|content| content.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    }

    pub fn close_and_wait(mut self) -> std::process::ExitStatus {
        self.stdin.take();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            if Instant::now() > deadline {
                let _ = self.child.kill();
                panic!("server did not exit after stdin close");
            }
            sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if self.owns_temp_dir {
            let _ = std::fs::remove_dir_all(&self.temp_dir);
        }
    }
}
