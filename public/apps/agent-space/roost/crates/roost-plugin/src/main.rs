mod assets;

use std::{convert::Infallible, net::SocketAddr, path::PathBuf, sync::Arc};

use anyhow::{Context, Result, bail};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    routing::{delete, get, post},
};
use clap::Parser;
use control_tower_plugin::{McpToolCatalog, McpToolDescriptor};
use futures_util::stream::{self, Stream};
use rmcp::handler::server::wrapper::Parameters;
use roost_broker::prelude::*;
use roost_core::prelude::*;
use roost_mcp::{
    AgentIdRequest, CreateAgentRequest, ListManagedAgentsRequest, ReadNotificationsRequest, RoostMcpServer,
    SendToAgentRequest,
};
use roost_store::SqliteStore;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::sync::broadcast;

#[derive(Debug, Parser)]
#[command(version, about = "Roost Control Tower UI/API plugin")]
struct Args {
    #[arg(long, env = "ROOST_STATE_PATH", default_value = ".roost/roost.sqlite3")]
    state_path: PathBuf,
    #[arg(long, env = "ROOST_ROLES_DIR", default_value = ".roost/roles")]
    roles_dir: PathBuf,
    #[arg(env = "CONTROL_TOWER_PLUGIN_TOKEN")]
    plugin_token: String,
    #[arg(long, env = "ROOST_PLUGIN_LISTEN_ADDR", default_value = "127.0.0.1:0")]
    listen_address: SocketAddr,
    #[arg(long, env = "ROOST_ZED_DISCOVERY_PATH")]
    zed_discovery_path: Option<PathBuf>,
    #[arg(long, env = "ROOST_ZED_POLL_INTERVAL_MS", default_value_t = 250)]
    zed_poll_interval_ms: u64,
}

#[derive(Clone)]
struct AppState {
    orchestrator: Arc<AgentOrchestrator>,
    mcp: RoostMcpServer,
    plugin_token: String,
}

#[derive(Serialize)]
struct StateResponse {
    agents: Vec<ManagedAgentStatus>,
}

#[derive(Debug, Deserialize)]
struct NotifyRequest {
    from: Option<String>,
    to: String,
    #[serde(default)]
    subject: String,
    body: String,
    source: Option<String>,
    kind: Option<String>,
    payload: Option<Value>,
    coalesce_key: Option<String>,
    dedupe_key: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ResolveActorRequest {
    thread_id: String,
}

#[derive(Debug, Deserialize)]
struct McpCallRequest {
    name: String,
    #[serde(default)]
    arguments: Value,
}

#[derive(Debug, Deserialize)]
struct PluginOperationRequest {
    operation: String,
    #[serde(default)]
    input: Value,
}

#[derive(Serialize)]
struct McpCallResponse {
    result: Option<Value>,
    error: Option<String>,
}

fn router(orchestrator: Arc<AgentOrchestrator>, plugin_token: String) -> Router {
    let state = AppState {
        mcp: RoostMcpServer::new(orchestrator.clone()),
        orchestrator,
        plugin_token,
    };

    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/api/state", get(state_endpoint))
        .route("/api/notify", post(notify_endpoint))
        .route("/api/agents", get(agents_endpoint).post(create_agent_endpoint))
        .route("/api/agents/{id}", delete(remove_agent_endpoint))
        .route("/api/agents/{id}/start", post(start_agent_endpoint))
        .route("/api/agents/{id}/stop", post(stop_agent_endpoint))
        .route("/api/events", get(events_endpoint))
        .route("/api/mcp/tools", get(mcp_tools_endpoint))
        .route("/api/mcp/call", post(mcp_call_endpoint))
        .route("/api/plugin/invoke", post(plugin_invoke_endpoint))
        .fallback(assets::fallback)
        .with_state(state)
}

async fn state_endpoint(State(state): State<AppState>) -> Result<Json<StateResponse>, (StatusCode, String)> {
    let agents = state.orchestrator.statuses().map_err(internal_error)?;
    Ok(Json(StateResponse { agents }))
}

async fn agents_endpoint(State(state): State<AppState>) -> Result<Json<Value>, (StatusCode, String)> {
    let agents = state.orchestrator.statuses().map_err(internal_error)?;
    Ok(Json(serde_json::json!({ "agents": agents })))
}

async fn create_agent_endpoint(
    State(state): State<AppState>,
    Json(request): Json<CreateAgentRequest>,
) -> Result<Json<ManagedAgentStatus>, (StatusCode, String)> {
    let status = state
        .orchestrator
        .create_agent(CreateAgent {
            id: request.id,
            display_name: request.display_name,
            role: request.role,
            instructions: request.instructions,
            workspace: request.workspace,
            profile: request.profile,
            model: request.model,
            autostart: request.autostart.unwrap_or(false),
        })
        .await
        .map_err(notify_error)?;
    Ok(Json(status))
}

async fn remove_agent_endpoint(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let removed = state.orchestrator.remove_agent(&id).map_err(notify_error)?;
    Ok(Json(serde_json::json!({ "removed": removed })))
}

async fn start_agent_endpoint(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ManagedAgentStatus>, (StatusCode, String)> {
    let status = state.orchestrator.start_agent(&id).await.map_err(notify_error)?;
    Ok(Json(status))
}

async fn stop_agent_endpoint(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ManagedAgentStatus>, (StatusCode, String)> {
    let status = state.orchestrator.stop_agent(&id).map_err(notify_error)?;
    Ok(Json(status))
}

fn changed_events(orchestrator: broadcast::Receiver<()>) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold(orchestrator, |mut orchestrator| async move {
        loop {
            match orchestrator.recv().await {
                Ok(()) => return Some((Ok(Event::default().data("changed")), orchestrator)),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    })
}

async fn events_endpoint(State(state): State<AppState>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    Sse::new(changed_events(state.orchestrator.subscribe())).keep_alive(KeepAlive::default())
}

async fn notify_endpoint(
    State(state): State<AppState>,
    Json(request): Json<NotifyRequest>,
) -> Result<Json<NotifyResult>, (StatusCode, String)> {
    let from = request.from.unwrap_or_else(|| "human".to_owned());
    let source = request.source.unwrap_or(from);
    let kind = request.kind.unwrap_or_else(|| "message".to_owned());
    let title = if request.subject.trim().is_empty() {
        format!("{kind} from {source}")
    } else {
        request.subject
    };
    let result = state
        .orchestrator
        .notify(NewNotification {
            agent_id: request.to,
            source,
            kind,
            title,
            body: request.body,
            payload: request.payload.unwrap_or(Value::Null),
            coalesce_key: request.coalesce_key,
            dedupe_key: request.dedupe_key,
        })
        .await
        .map_err(notify_error)?;
    Ok(Json(result))
}

async fn mcp_tools_endpoint() -> Json<McpToolCatalog> {
    let tools = roost_mcp::tool_descriptors()
        .into_iter()
        .map(|tool| McpToolDescriptor {
            name: format!("roost__{}", tool.name),
            description: tool.description.map(|description| description.into_owned()),
            input_schema: Value::Object((*tool.input_schema).clone()),
        })
        .collect();
    Json(McpToolCatalog { tools })
}

async fn mcp_call_endpoint(State(state): State<AppState>, Json(request): Json<McpCallRequest>) -> Json<McpCallResponse> {
    match dispatch_mcp_call(&state.mcp, &request.name, request.arguments).await {
        Ok(result) => Json(McpCallResponse {
            result: Some(result),
            error: None,
        }),
        Err(error) => Json(McpCallResponse {
            result: None,
            error: Some(error),
        }),
    }
}

async fn plugin_invoke_endpoint(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(request): Json<PluginOperationRequest>,
) -> Result<Json<McpCallResponse>, (StatusCode, String)> {
    let authorized = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|token| token == state.plugin_token);
    if !authorized {
        return Err((StatusCode::UNAUTHORIZED, "invalid plugin authorization".to_owned()));
    }

    let response = match dispatch_plugin_operation(&state, &request.operation, request.input).await {
        Ok(result) => McpCallResponse {
            result: Some(result),
            error: None,
        },
        Err(error) => McpCallResponse {
            result: None,
            error: Some(error),
        },
    };
    Ok(Json(response))
}

async fn dispatch_plugin_operation(state: &AppState, operation: &str, input: Value) -> Result<Value, String> {
    match operation {
        "state" => {
            let agents = state.orchestrator.statuses().map_err(|error| error.to_string())?;
            serde_json::to_value(StateResponse { agents }).map_err(|error| format!("encode Roost state: {error}"))
        }
        "list_managed_agents" => dispatch_mcp_call(&state.mcp, "roost__list_managed_agents", input).await,
        "notify" => {
            let request = decode_arguments::<NotifyRequest>(input)?;
            let response = notify_endpoint(State(state.clone()), Json(request))
                .await
                .map_err(|(_, error)| error)?;
            serde_json::to_value(response.0).map_err(|error| format!("encode Roost notification: {error}"))
        }
        "resolve_actor" => {
            let request = decode_arguments::<ResolveActorRequest>(input)?;
            let actor = state
                .orchestrator
                .resolve_actor(&request.thread_id)
                .map_err(|error| error.to_string())?;
            serde_json::to_value(serde_json::json!({ "actor": actor })).map_err(|error| format!("encode resolved actor: {error}"))
        }
        _ => Err(format!("unknown Roost plugin operation: {operation}")),
    }
}

async fn dispatch_mcp_call(server: &RoostMcpServer, name: &str, arguments: Value) -> Result<Value, String> {
    let response = match name {
        "roost__create_agent" => {
            let request = decode_arguments::<CreateAgentRequest>(arguments)?;
            server.create_agent(Parameters(request)).await?
        }
        "roost__list_managed_agents" => {
            let request = decode_arguments::<ListManagedAgentsRequest>(arguments)?;
            server.list_managed_agents(Parameters(request)).await?
        }
        "roost__start_agent" => {
            let request = decode_arguments::<AgentIdRequest>(arguments)?;
            server.start_agent(Parameters(request)).await?
        }
        "roost__stop_agent" => {
            let request = decode_arguments::<AgentIdRequest>(arguments)?;
            server.stop_agent(Parameters(request)).await?
        }
        "roost__remove_agent" => {
            let request = decode_arguments::<AgentIdRequest>(arguments)?;
            server.remove_agent(Parameters(request)).await?
        }
        "roost__send_to_agent" => {
            let request = decode_arguments::<SendToAgentRequest>(arguments)?;
            server.send_to_agent(Parameters(request)).await?
        }
        "roost__read_notifications" => {
            let request = decode_arguments::<ReadNotificationsRequest>(arguments)?;
            server.read_notifications(Parameters(request)).await?
        }
        _ => return Err(format!("unknown Roost tool: {name}")),
    };

    serde_json::from_str(&response).map_err(|error| format!("decode tool response: {error}"))
}

fn decode_arguments<T: DeserializeOwned>(arguments: Value) -> Result<T, String> {
    serde_json::from_value(arguments).map_err(|error| format!("invalid tool arguments: {error}"))
}

fn internal_error(error: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, error.to_string())
}

fn notify_error(error: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, error.to_string())
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    let args = Args::parse();
    if !args.listen_address.ip().is_loopback() {
        bail!("listen address must be loopback: {}", args.listen_address);
    }

    if let Some(parent) = args.state_path.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("create state directory {}", parent.display()))?;
    }
    let store = Arc::new(
        SqliteStore::open(&args.state_path).with_context(|| format!("open roost store at {}", args.state_path.display()))?,
    );
    let host: Arc<dyn ThreadHost> = Arc::new(ZedThreadHost::new(args.zed_discovery_path.clone()));
    let orchestrator = Arc::new(AgentOrchestrator::new(store, args.roles_dir, host));
    let poll_interval = std::time::Duration::from_millis(args.zed_poll_interval_ms.clamp(25, 60_000));
    tokio::spawn(orchestrator.clone().run_driver(poll_interval));

    let listener = tokio::net::TcpListener::bind(args.listen_address)
        .await
        .with_context(|| format!("bind Roost plugin at {}", args.listen_address))?;
    let port = listener.local_addr()?.port();
    println!("CT_PLUGIN_READY 1 {port}");
    use std::io::Write;
    std::io::stdout().flush().context("flush plugin readiness")?;

    axum::serve(listener, router(orchestrator, args.plugin_token))
        .await
        .context("serve Roost plugin")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request, Response},
    };
    use roost_store::SqliteStore;
    use tower::ServiceExt;

    use super::*;

    async fn send_request(app: &Router, method: Method, uri: &str, body: Option<Value>) -> Response<axum::body::Body> {
        send_request_with_token(app, method, uri, body, None).await
    }

    async fn send_authorized_request(
        app: &Router,
        method: Method,
        uri: &str,
        body: Option<Value>,
        token: &str,
    ) -> Response<axum::body::Body> {
        send_request_with_token(app, method, uri, body, Some(token)).await
    }

    async fn send_request_with_token(
        app: &Router,
        method: Method,
        uri: &str,
        body: Option<Value>,
        token: Option<&str>,
    ) -> Response<axum::body::Body> {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let body = match body {
            Some(body) => {
                request = request.header("content-type", "application/json");
                Body::from(serde_json::to_vec(&body).unwrap())
            }
            None => Body::empty(),
        };
        app.clone().oneshot(request.body(body).unwrap()).await.unwrap()
    }

    async fn json_body(response: Response<axum::body::Body>) -> Value {
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn test_orchestrator() -> Arc<AgentOrchestrator> {
        let store = Arc::new(SqliteStore::open_in_memory().unwrap());
        let host = Arc::new(FakeThreadHost::new());
        Arc::new(AgentOrchestrator::new(store, PathBuf::from("target/nonexistent-roost-plugin-roles"), host))
    }

    #[tokio::test]
    async fn managed_agent_routes_create_bind_and_queue() {
        let orchestrator = test_orchestrator();
        let app = router(orchestrator, "test-token".to_owned());

        let created = send_request(
            &app,
            Method::POST,
            "/api/mcp/call",
            Some(serde_json::json!({
                "name": "roost__create_agent",
                "arguments": { "id": "kiwi", "role": "qa", "autostart": false }
            })),
        )
        .await;
        assert_eq!(created.status(), StatusCode::OK);
        let created = json_body(created).await;
        assert_eq!(created["result"]["id"], "kiwi");
        assert_eq!(created["result"]["runtime"]["state"], "unbound");

        let notified = send_request(
            &app,
            Method::POST,
            "/api/notify",
            Some(serde_json::json!({
                "to": "qa",
                "subject": "files changed",
                "body": "src/a.rs",
                "source": "file-watcher",
                "kind": "files_changed",
                "coalesce_key": "watch:1",
                "dedupe_key": "watch:1:batch-1"
            })),
        )
        .await;
        assert_eq!(notified.status(), StatusCode::OK);
        let notified = json_body(notified).await;
        assert_eq!(notified["accepted"], true);
        assert_eq!(notified["duplicate"], false);
        assert_eq!(notified["queue_depth"], 0);

        let agents = send_request(&app, Method::GET, "/api/agents", None).await;
        let agents = json_body(agents).await;
        assert_eq!(agents["agents"][0]["id"], "kiwi");
        assert!(agents["agents"][0]["thread_id"].as_str().is_some());
        assert_eq!(agents["agents"][0]["runtime"]["state"], "busy");

        let resolved = send_authorized_request(
            &app,
            Method::POST,
            "/api/plugin/invoke",
            Some(serde_json::json!({
                "operation": "resolve_actor",
                "input": { "thread_id": agents["agents"][0]["thread_id"] }
            })),
            "test-token",
        )
        .await;
        let resolved = json_body(resolved).await;
        assert_eq!(resolved["result"]["actor"]["agent_id"], "kiwi");
        assert_eq!(resolved["result"]["actor"]["role"], "qa");
    }

    #[tokio::test]
    async fn http_routes_serve_state_and_managed_mcp() {
        let orchestrator = test_orchestrator();
        let app = router(orchestrator, "test-token".to_owned());

        let created = send_request(
            &app,
            Method::POST,
            "/api/agents",
            Some(serde_json::json!({ "id": "kiwi", "autostart": false })),
        )
        .await;
        assert_eq!(created.status(), StatusCode::OK);

        let state = send_request(&app, Method::GET, "/api/state", None).await;
        let state = json_body(state).await;
        assert_eq!(state["agents"][0]["id"], "kiwi");

        let health = send_request(&app, Method::GET, "/healthz", None).await;
        assert_eq!(health.status(), StatusCode::OK);

        let events = send_request(&app, Method::GET, "/api/events", None).await;
        assert_eq!(events.status(), StatusCode::OK);
        assert!(
            events.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("text/event-stream")
        );

        let root = send_request(&app, Method::GET, "/?plugin=roost", None).await;
        assert_eq!(root.status(), StatusCode::OK);
        assert!(root.headers().get("content-security-policy").is_none());

        let unauthorized = send_request(
            &app,
            Method::POST,
            "/api/plugin/invoke",
            Some(serde_json::json!({ "operation": "state", "input": null })),
        )
        .await;
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

        let list = send_authorized_request(
            &app,
            Method::POST,
            "/api/plugin/invoke",
            Some(serde_json::json!({ "operation": "list_managed_agents", "input": {} })),
            "test-token",
        )
        .await;
        assert_eq!(json_body(list).await["result"]["agents"][0]["id"], "kiwi");

        let bridged_notify = send_authorized_request(
            &app,
            Method::POST,
            "/api/plugin/invoke",
            Some(serde_json::json!({
                "operation": "notify",
                "input": { "from": "message-board", "to": "kiwi", "subject": "board", "body": "bridge" }
            })),
            "test-token",
        )
        .await;
        assert_eq!(json_body(bridged_notify).await["result"]["accepted"], true);
    }


    #[tokio::test]
    async fn mcp_calls_reject_unknown_tools_and_invalid_arguments() {
        let server = RoostMcpServer::new(test_orchestrator());
        let unknown = dispatch_mcp_call(&server, "not__a_tool", serde_json::json!({})).await;
        assert_eq!(unknown.unwrap_err(), "unknown Roost tool: not__a_tool");

        let invalid = dispatch_mcp_call(&server, "roost__create_agent", serde_json::json!({})).await;
        assert!(invalid.unwrap_err().contains("invalid tool arguments"));
    }
}
