use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};

struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
    temp_dir: PathBuf,
}

impl McpClient {
    fn start() -> Self {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("agent-knights-mcp-smoke-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let cards_json = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/shared/agent-knights-mtg/tests/fixtures/cards_small.json");
        let store_path = temp_dir.join("store.sqlite");
        let mut child = Command::new(env!("CARGO_BIN_EXE_agent-knights-simulator"))
            .env("AGENT_KNIGHTS_CARDS_PATH", &cards_json)
            .env("AGENT_KNIGHTS_STORE_PATH", &store_path)
            .env("AGENT_KNIGHTS_SIGNING_SECRET", "smoke-secret")
            .env("AGENT_KNIGHTS_USER_AGENT", "agent-knights-smoke")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn agent-knights-simulator");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin: Some(stdin),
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

    fn notify(&mut self, method: &str) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "method": method})).unwrap();
        stdin.flush().unwrap();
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

    fn close_and_wait(mut self) -> std::process::ExitStatus {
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
        let _ = std::fs::remove_dir_all(&self.temp_dir);
    }
}

#[test]
fn mcp_stdio_server_lists_tools_answers_calls_and_exits_on_stdin_close() {
    let mut client = McpClient::start();
    client.request(
        "initialize",
        Some(json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "agent-knights-smoke", "version": "0.1.0"}
        })),
    );
    client.notify("notifications/initialized");

    let tools = client.request("tools/list", Some(json!({})));
    let mut tool_names: Vec<String> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect();
    tool_names.sort();
    let expected = vec![
        "create_game",
        "get_game",
        "get_game_actions",
        "get_game_history",
        "get_game_messages",
        "get_game_state",
        "get_game_updates",
        "get_thoughts",
        "list_games",
        "pass_game_message_priority",
        "record_thought",
        "send_game_message",
        "submit_game_action",
    ];
    assert_eq!(tool_names, expected);

    let games = client.call("list_games", json!({}));
    assert_eq!(games["total"], 0);
    assert!(games["games"].as_array().unwrap().is_empty());

    let status = client.close_and_wait();
    assert!(status.success(), "server exited with {status}");
}
