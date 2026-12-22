use std::{
    collections::HashMap,
    path::PathBuf,
    process::Stdio,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
};

struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: Lines<BufReader<ChildStdout>>,
    next_id: u64,
    pending: HashMap<u64, Value>,
    dir: PathBuf,
}

impl Client {
    async fn start() -> Self {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("roost-stdio-{}-{nonce}", std::process::id()));
        let mut child = Command::new(env!("CARGO_BIN_EXE_roost"))
            .env("ROOST_STATE_PATH", dir.join("roost.sqlite3"))
            .env("ROOST_ROLES_DIR", dir.join("roles"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap()).lines();
        Self {
            child,
            stdin,
            stdout,
            next_id: 1,
            pending: HashMap::new(),
            dir,
        }
    }

    async fn write_line(&mut self, value: Value) {
        let mut line = serde_json::to_string(&value).unwrap();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).await.unwrap();
        self.stdin.flush().await.unwrap();
    }

    async fn send_request(&mut self, method: &str, params: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.write_line(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        id
    }

    async fn read_response(&mut self, id: u64) -> Value {
        if let Some(value) = self.pending.remove(&id) {
            return value;
        }
        loop {
            let line = tokio::time::timeout(Duration::from_secs(5), self.stdout.next_line())
                .await
                .expect("timed out waiting for MCP response")
                .unwrap()
                .expect("server closed stdout");
            let value: Value = serde_json::from_str(&line).unwrap();
            if let Some(response_id) = value.get("id").and_then(Value::as_u64) {
                if response_id == id {
                    return value;
                }
                self.pending.insert(response_id, value);
            }
        }
    }

    async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.send_request(method, params).await;
        self.read_response(id).await
    }

    async fn call_tool(&mut self, name: &str, arguments: Value) -> Result<Value, String> {
        let response = self
            .send_request("tools/call", json!({"name": name, "arguments": arguments}))
            .await;
        let id = response;
        let response = self.read_response(id).await;
        if let Some(error) = response.get("error") {
            return Err(error.to_string());
        }
        let result = &response["result"];
        let text = result["content"][0]["text"].as_str().unwrap_or("").to_owned();
        if result["isError"].as_bool() == Some(true) {
            return Err(text);
        }
        serde_json::from_str(&text).map_err(|error| error.to_string())
    }
}

#[tokio::test]
async fn two_roles_wake_and_ack_over_stdio() {
    let mut client = Client::start().await;

    client
        .request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "roost-test", "version": "0.1.0"}
            }),
        )
        .await;
    client
        .write_line(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .await;

    let tools = client.request("tools/list", json!({})).await;
    let tool_names: Vec<String> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect();
    for expected in [
        "assume_role",
        "wait_for_messages",
        "send_message",
        "ack",
        "read_messages",
        "release_role",
        "list_agents",
        "list_roles",
    ] {
        assert!(tool_names.contains(&expected.to_owned()), "missing tool {expected}");
    }

    let dev = client.call_tool("assume_role", json!({"role": "dev-agent"})).await.unwrap();
    let designer = client.call_tool("assume_role", json!({"role": "designer"})).await.unwrap();
    let dev_token = dev["token"].as_str().unwrap().to_owned();
    let designer_token = designer["token"].as_str().unwrap().to_owned();

    let wait_id = client
        .send_request(
            "tools/call",
            json!({"name": "wait_for_messages", "arguments": {"token": dev_token}}),
        )
        .await;

    let mut parked = false;
    for _ in 0..200 {
        let agents = client.call_tool("list_agents", json!({})).await.unwrap();
        let online = agents["agents"]
            .as_array()
            .unwrap()
            .iter()
            .any(|agent| agent["role"] == "dev-agent" && agent["online"] == true);
        if online {
            parked = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(parked, "dev-agent never parked");

    let send_id = client
        .send_request(
            "tools/call",
            json!({
                "name": "send_message",
                "arguments": {
                    "token": designer_token,
                    "to": "dev-agent",
                    "subject": "sync",
                    "body": "build is green"
                }
            }),
        )
        .await;

    let wait_response = client.read_response(wait_id).await;
    let send_response = client.read_response(send_id).await;

    let wait_text = wait_response["result"]["content"][0]["text"].as_str().unwrap();
    let wait_value: Value = serde_json::from_str(wait_text).unwrap();
    assert_eq!(wait_value["status"], "messages");
    assert_eq!(wait_value["messages"][0]["body"], "build is green");
    let message_id = wait_value["messages"][0]["id"].as_i64().unwrap();

    let send_text = send_response["result"]["content"][0]["text"].as_str().unwrap();
    let send_value: Value = serde_json::from_str(send_text).unwrap();
    assert_eq!(send_value["id"], message_id);

    let acked = client
        .call_tool("ack", json!({"token": dev_token, "ids": [message_id]}))
        .await
        .unwrap();
    assert_eq!(acked["acked"], 1);

    let _ = client.child.kill().await;
    let _ = std::fs::remove_dir_all(&client.dir);
}
