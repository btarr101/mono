//! Client for the Zed Agent Thread API (`crates/agent_thread_api` in the Zed
//! fork). One shared listener per Zed workspace; Roost stores the thread
//! bindings and drives turns through this host.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::TcpStream,
    time::{Instant, timeout},
};

use crate::thread_host::*;

const PROTOCOL_VERSION: u8 = 1;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const CREATE_TURN_WAIT: Duration = Duration::from_secs(2);
const MAX_RESPONSE_BYTES: u64 = 8 * 1024 * 1024;
const DEFAULT_DISCOVERY_PATH: &str = ".zed/agent-thread-api.json";

#[derive(Clone, Debug, Deserialize)]
struct DiscoveryFile {
    version: u8,
    protocol_version: u8,
    transport: Transport,
    endpoint: String,
    token: String,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Transport {
    UnixSocket,
    Tcp,
}

#[derive(Debug, Deserialize)]
struct ApiErrorBody {
    code: String,
    #[serde(default)]
    message: String,
}

#[derive(Debug, Deserialize)]
struct ApiResponseBody {
    #[serde(default)]
    result: Option<Value>,
    #[serde(default)]
    error: Option<ApiErrorBody>,
}

pub struct ZedThreadHost {
    configured_discovery: Option<PathBuf>,
    thread_discoveries: Mutex<HashMap<String, PathBuf>>,
    event_discovery: Mutex<Option<PathBuf>>,
    next_request: AtomicU64,
}

impl ZedThreadHost {
    pub fn new(configured_discovery: Option<PathBuf>) -> Self {
        Self {
            configured_discovery,
            thread_discoveries: Mutex::new(HashMap::new()),
            event_discovery: Mutex::new(None),
            next_request: AtomicU64::new(0),
        }
    }

    fn lock_discoveries(&self) -> MutexGuard<'_, HashMap<String, PathBuf>> {
        self.thread_discoveries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn default_discovery(&self) -> PathBuf {
        self.configured_discovery.clone().unwrap_or_else(|| {
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            find_discovery_path(&cwd)
        })
    }

    fn discovery_for_workspace(&self, workspace: &str) -> PathBuf {
        if let Some(path) = &self.configured_discovery {
            return path.clone();
        }
        let workspace = Path::new(workspace);
        let root = if workspace.is_absolute() {
            workspace.to_path_buf()
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(workspace)
        };
        find_discovery_path(&root)
    }

    fn discovery_for_thread(&self, thread_id: &str) -> PathBuf {
        self.lock_discoveries()
            .get(thread_id)
            .cloned()
            .unwrap_or_else(|| self.default_discovery())
    }

    fn discovery_for_events(&self) -> PathBuf {
        self.event_discovery
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .unwrap_or_else(|| self.default_discovery())
    }

    fn remember_thread(&self, thread_id: &str, discovery_path: &Path) {
        self.lock_discoveries()
            .insert(thread_id.to_owned(), discovery_path.to_path_buf());
        let mut event_discovery = self.event_discovery.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if event_discovery.is_none() {
            *event_discovery = Some(discovery_path.to_path_buf());
        }
    }

    fn next_request_id(&self) -> String {
        format!(
            "roost-zed-{}-{}",
            std::process::id(),
            self.next_request.fetch_add(1, Ordering::Relaxed) + 1
        )
    }

    fn read_discovery(&self, path: &Path) -> Result<DiscoveryFile, ThreadHostError> {
        let bytes = std::fs::read(path).map_err(|error| {
            ThreadHostError::Unavailable(format!("read thread API discovery {}: {error}", path.display()))
        })?;
        let discovery: DiscoveryFile = serde_json::from_slice(&bytes).map_err(|error| {
            ThreadHostError::Unavailable(format!("parse thread API discovery {}: {error}", path.display()))
        })?;
        if discovery.version != 1 || discovery.protocol_version != PROTOCOL_VERSION {
            return Err(ThreadHostError::Unavailable(format!(
                "unsupported thread API discovery version {}.{}",
                discovery.version, discovery.protocol_version
            )));
        }
        Ok(discovery)
    }

    async fn call(
        &self,
        discovery_path: &Path,
        method: &str,
        params: Value,
        request_id: Option<&str>,
        not_found_thread: Option<&str>,
    ) -> Result<Value, ThreadHostError> {
        let discovery = self.read_discovery(discovery_path)?;
        let request_id = request_id
            .map(str::to_owned)
            .unwrap_or_else(|| self.next_request_id());
        let request = json!({
            "version": PROTOCOL_VERSION,
            "token": discovery.token,
            "request_id": request_id,
            "method": method,
            "params": params,
        });
        let bytes = serde_json::to_vec(&request)
            .map_err(|error| ThreadHostError::Unavailable(format!("encode thread API request: {error}")))?;

        let response = timeout(REQUEST_TIMEOUT, exchange(&discovery, &bytes))
            .await
            .map_err(|_| ThreadHostError::Unavailable("thread API request timed out".to_owned()))?
            .map_err(ThreadHostError::Unavailable)?;

        match response.error {
            Some(error) => Err(map_api_error(&error.code, &error.message, not_found_thread)),
            None => Ok(response.result.unwrap_or(Value::Null)),
        }
    }

    async fn state_at(&self, discovery_path: &Path, thread_id: &str) -> Result<ThreadStateInfo, ThreadHostError> {
        let result = self
            .call(
                discovery_path,
                "threads.get",
                json!({ "thread_id": thread_id }),
                None,
                Some(thread_id),
            )
            .await?;
        let thread = result.get("thread").cloned().unwrap_or(Value::Null);
        let raw_state = thread.get("state").and_then(Value::as_str).unwrap_or_default();
        let state = parse_thread_state(raw_state)
            .ok_or_else(|| ThreadHostError::Rejected(format!("thread API returned unknown state {raw_state:?}")))?;
        Ok(ThreadStateInfo {
            thread_id: thread_id.to_owned(),
            state,
            turn_id: thread.get("turn_id").and_then(turn_id_from_value),
            last_error: None,
        })
    }
}

#[async_trait]
impl ThreadHost for ZedThreadHost {
    async fn create_thread(&self, request: CreateThreadRequest) -> Result<CreatedThread, ThreadHostError> {
        let discovery_path = self.discovery_for_workspace(&request.workspace);
        let mut params = json!({ "title": request.title });
        if let Some(model) = trimmed(&request.model) {
            params["model"] = json!(model);
        }
        if let Some(instructions) = trimmed(&request.instructions) {
            params["instructions"] = json!(instructions);
        }
        if let Some(initial_prompt) = trimmed(&request.initial_prompt) {
            params["initial_prompt"] = json!(initial_prompt);
        }

        let result = self
            .call(&discovery_path, "threads.create", params, None, None)
            .await?;
        let thread_id = result
            .get("thread_id")
            .and_then(Value::as_str)
            .ok_or_else(|| ThreadHostError::Rejected("threads.create response is missing thread_id".to_owned()))?
            .to_owned();
        self.remember_thread(&thread_id, &discovery_path);

        let auto_submitted = trimmed(&request.initial_prompt).is_some();
        if !auto_submitted {
            let state = self
                .state_at(&discovery_path, &thread_id)
                .await
                .map(|info| info.state)
                .unwrap_or(ThreadState::Idle);
            return Ok(CreatedThread { thread_id, state });
        }

        // threads.create auto-submits the seeded prompt, but the turn starts on
        // Zed's next executor tick. Wait briefly for it so callers do not send
        // the same batch again as a second prompt.
        let deadline = Instant::now() + CREATE_TURN_WAIT;
        let mut state = ThreadState::Running;
        loop {
            match self.state_at(&discovery_path, &thread_id).await {
                Ok(info) => {
                    state = info.state;
                    if info.state != ThreadState::Idle {
                        break;
                    }
                }
                Err(_) => break,
            }
            if Instant::now() >= deadline {
                state = ThreadState::Running;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok(CreatedThread { thread_id, state })
    }

    async fn prompt(&self, thread_id: &str, request: PromptRequest) -> Result<PromptOutcome, ThreadHostError> {
        let discovery_path = self.discovery_for_thread(thread_id);
        let info = self.state_at(&discovery_path, thread_id).await?;
        match info.state {
            ThreadState::Idle => {}
            ThreadState::Running | ThreadState::AwaitingConfirmation => return Ok(PromptOutcome::Busy),
            ThreadState::Failed | ThreadState::Closed => {
                return Err(ThreadHostError::Rejected(format!(
                    "thread {thread_id} is not accepting prompts"
                )));
            }
        }

        let request_id = if request.client_request_id.trim().is_empty() {
            None
        } else {
            Some(request.client_request_id.as_str())
        };
        let result = self
            .call(
                &discovery_path,
                "threads.prompt",
                json!({ "thread_id": thread_id, "text": request.text }),
                request_id,
                Some(thread_id),
            )
            .await?;
        match result.get("outcome").and_then(Value::as_str) {
            Some("accepted") => Ok(PromptOutcome::Accepted {
                turn_id: result.get("turn_id").and_then(turn_id_from_value),
            }),
            Some("queued") => Ok(PromptOutcome::Busy),
            Some(other) => Err(ThreadHostError::Rejected(format!(
                "threads.prompt returned unknown outcome {other:?}"
            ))),
            None => Err(ThreadHostError::Rejected(
                "threads.prompt response is missing outcome".to_owned(),
            )),
        }
    }

    async fn thread_state(&self, thread_id: &str) -> Result<ThreadStateInfo, ThreadHostError> {
        let discovery_path = self.discovery_for_thread(thread_id);
        self.state_at(&discovery_path, thread_id).await
    }

    async fn events(&self, after_sequence: u64) -> Result<ThreadEventPage, ThreadHostError> {
        let discovery_path = self.discovery_for_events();
        let result = self
            .call(
                &discovery_path,
                "events.subscribe",
                json!({ "after_sequence": after_sequence, "limit": 200 }),
                None,
                None,
            )
            .await?;
        let last_sequence = result.get("last_sequence").and_then(Value::as_u64).unwrap_or(0);
        let resync_required = result
            .get("resync_required")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let events = result
            .get("events")
            .and_then(Value::as_array)
            .map(|records| records.iter().filter_map(parse_event_record).collect())
            .unwrap_or_default();
        Ok(ThreadEventPage {
            last_sequence,
            resync_required,
            events,
        })
    }
}

fn find_discovery_path(start: &Path) -> PathBuf {
    start
        .ancestors()
        .map(|directory| directory.join(DEFAULT_DISCOVERY_PATH))
        .find(|path| path.is_file())
        .unwrap_or_else(|| start.join(DEFAULT_DISCOVERY_PATH))
}

fn trimmed(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|value| !value.is_empty())
}

fn map_api_error(code: &str, message: &str, not_found_thread: Option<&str>) -> ThreadHostError {
    let detail = if message.is_empty() || message == code {
        code.to_owned()
    } else {
        format!("{code}: {message}")
    };
    match code {
        "THREAD_NOT_FOUND" => ThreadHostError::NotFound(not_found_thread.unwrap_or(message).to_owned()),
        "INSTANCE_UNAVAILABLE" | "UNSUPPORTED_CAPABILITY" => ThreadHostError::Unavailable(detail),
        _ => ThreadHostError::Rejected(detail),
    }
}

fn parse_thread_state(raw: &str) -> Option<ThreadState> {
    match raw {
        "idle" => Some(ThreadState::Idle),
        "running" | "unconfirmed" => Some(ThreadState::Running),
        "awaiting_confirmation" => Some(ThreadState::AwaitingConfirmation),
        "failed" => Some(ThreadState::Failed),
        "closed" => Some(ThreadState::Closed),
        _ => None,
    }
}

fn turn_id_from_value(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

fn parse_event_record(record: &Value) -> Option<ThreadEventEnvelope> {
    let sequence = record.get("sequence").and_then(Value::as_u64)?;
    let thread_id = record.get("thread_id").and_then(Value::as_str)?.to_owned();
    let kind = record.get("kind").and_then(Value::as_str)?;
    let event = match kind {
        "thread.state_changed" => {
            let raw_state = record.get("state").and_then(Value::as_str)?;
            ThreadEvent::StateChanged {
                thread_id,
                state: parse_thread_state(raw_state)?,
            }
        }
        "turn.completed" | "turn.cancelled" => ThreadEvent::TurnCompleted {
            thread_id,
            turn_id: record.get("turn_id").and_then(turn_id_from_value),
        },
        "turn.failed" => ThreadEvent::TurnFailed {
            thread_id,
            error: record
                .get("stop_reason")
                .and_then(Value::as_str)
                .unwrap_or("error")
                .to_owned(),
        },
        "thread.closed" => ThreadEvent::ThreadClosed { thread_id },
        "thread.created" => return None,
        _ => return None,
    };
    Some(ThreadEventEnvelope { sequence, event })
}

async fn exchange(discovery: &DiscoveryFile, request: &[u8]) -> Result<ApiResponseBody, String> {
    match discovery.transport {
        Transport::Tcp => {
            let stream = TcpStream::connect(&discovery.endpoint)
                .await
                .map_err(|error| format!("connect thread API {}: {error}", discovery.endpoint))?;
            exchange_stream(stream, request).await
        }
        Transport::UnixSocket => {
            #[cfg(unix)]
            {
                let stream = tokio::net::UnixStream::connect(&discovery.endpoint)
                    .await
                    .map_err(|error| format!("connect thread API socket {}: {error}", discovery.endpoint))?;
                exchange_stream(stream, request).await
            }
            #[cfg(not(unix))]
            {
                let _ = request;
                Err("unix socket thread API transport is not supported on this platform".to_owned())
            }
        }
    }
}

async fn exchange_stream<S>(stream: S, request: &[u8]) -> Result<ApiResponseBody, String>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (read_half, mut write_half) = tokio::io::split(stream);
    write_half
        .write_all(request)
        .await
        .map_err(|error| format!("write thread API request: {error}"))?;
    write_half
        .write_all(b"\n")
        .await
        .map_err(|error| format!("write thread API request: {error}"))?;
    write_half
        .flush()
        .await
        .map_err(|error| format!("flush thread API request: {error}"))?;

    let mut reader = BufReader::new(read_half).take(MAX_RESPONSE_BYTES + 1);
    let mut response = Vec::new();
    reader
        .read_to_end(&mut response)
        .await
        .map_err(|error| format!("read thread API response: {error}"))?;
    if response.is_empty() {
        return Err("thread API closed without a response".to_owned());
    }
    if response.len() as u64 > MAX_RESPONSE_BYTES {
        return Err("thread API response exceeded size limit".to_owned());
    }
    serde_json::from_slice(&response).map_err(|error| format!("parse thread API response: {error}"))
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    };

    use serde_json::Value;
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
    };

    use super::*;

    #[derive(Default)]
    struct MockState {
        state: String,
        turn_id: Option<u64>,
        prompts: Vec<(String, String)>,
        events: Vec<Value>,
        last_sequence: u64,
    }

    fn push_event(state: &mut MockState, kind: &str, state_name: &str, turn_id: Option<u64>) {
        state.last_sequence += 1;
        state.events.push(json!({
            "kind": kind,
            "thread_id": "zed-thread-1",
            "state": state_name,
            "turn_id": turn_id,
            "timestamp_ms": 1,
            "sequence": state.last_sequence,
        }));
    }

    async fn handle_connection(stream: tokio::net::TcpStream, state: Arc<Mutex<MockState>>) {
        let (read_half, mut write_half) = stream.into_split();
        let mut reader = BufReader::new(read_half);
        let mut line = String::new();
        if reader.read_line(&mut line).await.is_err() {
            return;
        }
        let request: Value = serde_json::from_str(&line).unwrap();
        let request_id = request["request_id"].as_str().unwrap_or_default().to_owned();
        let token = request["token"].as_str().unwrap_or_default();
        let method = request["method"].as_str().unwrap_or_default();
        let params = &request["params"];

        let response = if token != "test-token" {
            json!({ "version": 1, "request_id": request_id, "error": { "code": "UNAUTHORIZED", "message": "UNAUTHORIZED" } })
        } else {
            let mut state = state.lock().unwrap();
            match method {
                "threads.create" => {
                    if params.get("initial_prompt").is_some() {
                        state.state = "running".to_owned();
                        state.turn_id = Some(1);
                        push_event(&mut state, "thread.created", "idle", None);
                        push_event(&mut state, "thread.state_changed", "running", Some(1));
                    } else {
                        state.state = "idle".to_owned();
                    }
                    json!({ "version": 1, "request_id": request_id, "result": { "thread_id": "zed-thread-1", "outcome": "created" } })
                }
                "threads.get" => {
                    if params["thread_id"] == "zed-thread-1" {
                        json!({
                            "version": 1,
                            "request_id": request_id,
                            "result": {
                                "instance_id": "instance",
                                "epoch": "epoch",
                                "thread": {
                                    "thread_id": "zed-thread-1",
                                    "state": state.state,
                                    "turn_id": state.turn_id,
                                    "archived": false,
                                    "last_sequence": state.last_sequence,
                                }
                            }
                        })
                    } else {
                        json!({ "version": 1, "request_id": request_id, "error": { "code": "THREAD_NOT_FOUND", "message": "THREAD_NOT_FOUND" } })
                    }
                }
                "threads.prompt" => {
                    state.prompts.push((
                        params["thread_id"].as_str().unwrap_or_default().to_owned(),
                        params["text"].as_str().unwrap_or_default().to_owned(),
                    ));
                    if state.state == "idle" {
                        state.state = "running".to_owned();
                        state.turn_id = Some(1);
                        push_event(&mut state, "thread.state_changed", "running", Some(1));
                        json!({
                            "version": 1,
                            "request_id": request_id,
                            "result": { "thread_id": "zed-thread-1", "outcome": "accepted", "queued": false, "turn_id": 1 }
                        })
                    } else {
                        json!({
                            "version": 1,
                            "request_id": request_id,
                            "result": { "thread_id": "zed-thread-1", "outcome": "queued", "queued": true, "turn_id": null }
                        })
                    }
                }
                "events.subscribe" => {
                    let after = params["after_sequence"].as_u64().unwrap_or(0);
                    let resync_required = after > state.last_sequence;
                    let events = if resync_required {
                        Vec::new()
                    } else {
                        state
                            .events
                            .iter()
                            .filter(|event| event["sequence"].as_u64().is_some_and(|sequence| sequence > after))
                            .cloned()
                            .collect::<Vec<_>>()
                    };
                    json!({
                        "version": 1,
                        "request_id": request_id,
                        "result": {
                            "instance_id": "instance",
                            "epoch": "epoch",
                            "last_sequence": state.last_sequence,
                            "resync_required": resync_required,
                            "events": events,
                        }
                    })
                }
                _ => json!({ "version": 1, "request_id": request_id, "error": { "code": "UNSUPPORTED_CAPABILITY", "message": "UNSUPPORTED_CAPABILITY" } }),
            }
        };

        let mut bytes = serde_json::to_vec(&response).unwrap();
        bytes.push(b'\n');
        let _ = write_half.write_all(&bytes).await;
        let _ = write_half.flush().await;
    }

    async fn spawn_mock_zed() -> (Arc<Mutex<MockState>>, PathBuf, tokio::task::JoinHandle<()>) {
        static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(MockState {
            state: "idle".to_owned(),
            ..MockState::default()
        }));
        let server_state = state.clone();
        let server = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let state = server_state.clone();
                tokio::spawn(handle_connection(stream, state));
            }
        });
        let discovery_path = std::env::temp_dir().join(format!(
            "roost-zed-test-{}-{}.json",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        let discovery = json!({
            "version": 1,
            "protocol_version": 1,
            "transport": "tcp",
            "endpoint": addr.to_string(),
            "token": "test-token",
            "pid": 1,
            "instance_id": "instance",
            "workspace": "/workspace",
        });
        std::fs::write(&discovery_path, serde_json::to_vec(&discovery).unwrap()).unwrap();
        (state, discovery_path, server)
    }

    #[test]
    fn discovers_workspace_file_above_plugin_working_directory() {
        static NEXT_DIR: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "roost-workspace-discovery-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        let plugin_dir = root.join("public/apps/agent-space");
        let discovery_path = root.join(DEFAULT_DISCOVERY_PATH);
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::create_dir_all(discovery_path.parent().unwrap()).unwrap();
        std::fs::write(&discovery_path, b"{}").unwrap();

        assert_eq!(find_discovery_path(&plugin_dir), discovery_path);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn creates_prompts_and_reports_thread_state() {
        let (state, discovery_path, _server) = spawn_mock_zed().await;
        let host = ZedThreadHost::new(Some(discovery_path.clone()));

        let created = host
            .create_thread(CreateThreadRequest {
                workspace: ".".to_owned(),
                title: "kiwi".to_owned(),
                profile: None,
                model: Some("model-a".to_owned()),
                instructions: Some("charter".to_owned()),
                initial_prompt: Some("wake up".to_owned()),
            })
            .await
            .unwrap();
        assert_eq!(created.thread_id, "zed-thread-1");
        assert_eq!(created.state, ThreadState::Running);

        let busy = host
            .prompt(
                "zed-thread-1",
                PromptRequest {
                    text: "while running".to_owned(),
                    client_request_id: "batch-busy".to_owned(),
                    interrupt: false,
                },
            )
            .await
            .unwrap();
        assert_eq!(busy, PromptOutcome::Busy);
        assert_eq!(state.lock().unwrap().prompts.len(), 0);

        {
            let mut state = state.lock().unwrap();
            state.state = "idle".to_owned();
            state.turn_id = None;
        }
        let accepted = host
            .prompt(
                "zed-thread-1",
                PromptRequest {
                    text: "handle batch".to_owned(),
                    client_request_id: "batch-2".to_owned(),
                    interrupt: false,
                },
            )
            .await
            .unwrap();
        assert_eq!(
            accepted,
            PromptOutcome::Accepted {
                turn_id: Some("1".to_owned())
            }
        );
        assert_eq!(state.lock().unwrap().prompts.len(), 1);

        let info = host.thread_state("zed-thread-1").await.unwrap();
        assert_eq!(info.state, ThreadState::Running);
        assert_eq!(info.turn_id.as_deref(), Some("1"));
    }

    #[tokio::test]
    async fn maps_not_found_and_cursor_events() {
        let (_state, discovery_path, server) = spawn_mock_zed().await;
        let host = ZedThreadHost::new(Some(discovery_path.clone()));

        let missing = host.thread_state("missing").await.unwrap_err();
        match missing {
            ThreadHostError::NotFound(_) => {}
            other => panic!("expected NotFound, got {other:?}"),
        }

        host.create_thread(CreateThreadRequest {
            workspace: ".".to_owned(),
            title: "kiwi".to_owned(),
            profile: None,
            model: None,
            instructions: None,
            initial_prompt: Some("wake up".to_owned()),
        })
        .await
        .unwrap();

        let page = host.events(0).await.unwrap();
        assert!(!page.resync_required);
        assert_eq!(page.events.len(), 1, "thread.created is ignored; state change is forwarded");
        assert_eq!(
            page.events[0].event,
            ThreadEvent::StateChanged {
                thread_id: "zed-thread-1".to_owned(),
                state: ThreadState::Running,
            }
        );

        let tail = host.events(u64::MAX).await.unwrap();
        assert!(tail.resync_required);
        assert_eq!(tail.last_sequence, page.last_sequence);
        assert!(tail.events.is_empty());

        drop(host);
        let _ = std::fs::remove_file(discovery_path);
        server.abort();
    }
}
