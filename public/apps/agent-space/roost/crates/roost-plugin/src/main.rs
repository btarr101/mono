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
    AckRequest, AgentIdRequest, AssumeRoleRequest, CreateAgentRequest, ListAgentsRequest, ListRolesRequest, ReadMessagesRequest,
    ReadNotificationsRequest, ReleaseRoleRequest, RoostMcpServer, SendMessageRequest, SendToAgentRequest, WaitForMessagesRequest,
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
    #[arg(long, env = "ROOST_MAX_HOPS", default_value_t = roost_core::DEFAULT_MAX_HOPS)]
    max_hops: u32,
    #[arg(
        long,
        env = "ROOST_TOKEN_IDLE_TIMEOUT_SECS",
        default_value_t = roost_core::DEFAULT_TOKEN_IDLE_TIMEOUT_SECS
    )]
    token_idle_timeout_secs: u64,
    #[arg(env = "CONTROL_TOWER_PLUGIN_TOKEN")]
    plugin_token: String,
    #[arg(long, env = "ROOST_PLUGIN_LISTEN_ADDR", default_value = "127.0.0.1:0")]
    listen_address: SocketAddr,
}

#[derive(Clone)]
struct AppState {
    broker: RoostBroker,
    orchestrator: Arc<AgentOrchestrator>,
    mcp: RoostMcpServer,
    plugin_token: String,
}

#[derive(Serialize)]
struct StateResponse {
    agents: Vec<roost_broker::AgentStatus>,
    managed_agents: Vec<ManagedAgentStatus>,
    messages: Vec<roost_core::MailboxEntry>,
}

#[derive(Debug, Deserialize)]
struct NotifyRequest {
    from: Option<String>,
    to: String,
    #[serde(default)]
    subject: String,
    body: String,
    reply_to: Option<i64>,
    source: Option<String>,
    kind: Option<String>,
    payload: Option<Value>,
    coalesce_key: Option<String>,
    dedupe_key: Option<String>,
}

#[derive(Serialize)]
struct NotifyResponse {
    id: i64,
    hop: u32,
    needs_human: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    duplicate: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    queue_depth: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct ResolveActorRequest {
    thread_id: String,
}

#[derive(Debug, Deserialize)]
struct RequeueRequest {
    role: String,
}

#[derive(Serialize)]
struct RequeueResponse {
    requeued: u32,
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

fn router(broker: RoostBroker, orchestrator: Arc<AgentOrchestrator>, plugin_token: String) -> Router {
    let state = AppState {
        mcp: RoostMcpServer::with_orchestrator(broker.clone(), orchestrator.clone()),
        broker,
        orchestrator,
        plugin_token,
    };

    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/api/state", get(state_endpoint))
        .route("/api/notify", post(notify_endpoint))
        .route("/api/requeue", post(requeue_endpoint))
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
    let agents = state.broker.list_agents().map_err(internal_error)?;
    let managed_agents = state.orchestrator.statuses().map_err(internal_error)?;
    let messages = state.broker.recent_entries(Some(100)).map_err(internal_error)?;
    Ok(Json(StateResponse {
        agents,
        managed_agents,
        messages,
    }))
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

fn combined_changed_events(
    broker: broadcast::Receiver<()>,
    orchestrator: broadcast::Receiver<()>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold((broker, orchestrator), |(mut broker, mut orchestrator)| async move {
        loop {
            let received = tokio::select! {
                result = broker.recv() => result,
                result = orchestrator.recv() => result,
            };
            match received {
                Ok(()) => return Some((Ok(Event::default().data("changed")), (broker, orchestrator))),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    })
}

async fn events_endpoint(State(state): State<AppState>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    Sse::new(combined_changed_events(
        state.broker.subscribe(),
        state.orchestrator.subscribe(),
    ))
    .keep_alive(KeepAlive::default())
}

async fn notify_endpoint(
    State(state): State<AppState>,
    Json(request): Json<NotifyRequest>,
) -> Result<Json<NotifyResponse>, (StatusCode, String)> {
    let from = request.from.unwrap_or_else(|| "human".to_owned());
    if state.orchestrator.has_agent(&request.to).map_err(notify_error)? {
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
        return Ok(Json(NotifyResponse {
            id: result.notification_id,
            hop: 0,
            needs_human: false,
            duplicate: Some(result.duplicate),
            queue_depth: Some(result.queue_depth),
        }));
    }

    let sent = state
        .broker
        .send_from_system(&from, &request.to, &request.subject, &request.body, request.reply_to)
        .map_err(notify_error)?;
    Ok(Json(NotifyResponse {
        id: sent.id,
        hop: sent.hop,
        needs_human: sent.needs_human,
        duplicate: None,
        queue_depth: None,
    }))
}

async fn requeue_endpoint(
    State(state): State<AppState>,
    Json(request): Json<RequeueRequest>,
) -> Result<Json<RequeueResponse>, (StatusCode, String)> {
    let requeued = state.broker.requeue_held(&request.role).map_err(notify_error)?;
    Ok(Json(RequeueResponse { requeued }))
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
            let state = StateResponse {
                agents: state.broker.list_agents().map_err(|error| error.to_string())?,
                managed_agents: state.orchestrator.statuses().map_err(|error| error.to_string())?,
                messages: state.broker.recent_entries(Some(100)).map_err(|error| error.to_string())?,
            };
            serde_json::to_value(state).map_err(|error| format!("encode Roost state: {error}"))
        }
        "list_roles" => dispatch_mcp_call(&state.mcp, "roost__list_roles", input).await,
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
        "roost__assume_role" => {
            let request = decode_arguments::<AssumeRoleRequest>(arguments)?;
            server.assume_role(Parameters(request)).await?
        }
        "roost__wait_for_messages" => {
            let request = decode_arguments::<WaitForMessagesRequest>(arguments)?;
            server.wait_for_messages(Parameters(request)).await?
        }
        "roost__send_message" => {
            let request = decode_arguments::<SendMessageRequest>(arguments)?;
            server.send_message(Parameters(request)).await?
        }
        "roost__ack" => {
            let request = decode_arguments::<AckRequest>(arguments)?;
            server.ack(Parameters(request)).await?
        }
        "roost__read_messages" => {
            let request = decode_arguments::<ReadMessagesRequest>(arguments)?;
            server.read_messages(Parameters(request)).await?
        }
        "roost__release_role" => {
            let request = decode_arguments::<ReleaseRoleRequest>(arguments)?;
            server.release_role(Parameters(request)).await?
        }
        "roost__list_agents" => {
            let request = decode_arguments::<ListAgentsRequest>(arguments)?;
            server.list_agents(Parameters(request)).await?
        }
        "roost__list_roles" => {
            let request = decode_arguments::<ListRolesRequest>(arguments)?;
            server.list_roles(Parameters(request)).await?
        }
        "roost__create_agent" => {
            let request = decode_arguments::<CreateAgentRequest>(arguments)?;
            server.create_agent(Parameters(request)).await?
        }
        "roost__list_managed_agents" => {
            let request = decode_arguments::<ListAgentsRequest>(arguments)?;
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
    let config = RoostConfig {
        roles_dir: args.roles_dir.clone(),
        max_hops: args.max_hops,
        token_idle_timeout_secs: args.token_idle_timeout_secs,
    };
    let broker = RoostBroker::with_shared_store(store.clone(), config);
    let host: Arc<dyn ThreadHost> = Arc::new(UnavailableThreadHost);
    let orchestrator = Arc::new(AgentOrchestrator::new(store, args.roles_dir, host));

    let listener = tokio::net::TcpListener::bind(args.listen_address)
        .await
        .with_context(|| format!("bind Roost plugin at {}", args.listen_address))?;
    let port = listener.local_addr()?.port();
    println!("CT_PLUGIN_READY 1 {port}");
    use std::io::Write;
    std::io::stdout().flush().context("flush plugin readiness")?;

    axum::serve(listener, router(broker, orchestrator, args.plugin_token))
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
    use roost_core::RoostConfig;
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

    fn test_services() -> (RoostBroker, Arc<AgentOrchestrator>) {
        let store = Arc::new(SqliteStore::open_in_memory().unwrap());
        let config = RoostConfig {
            roles_dir: PathBuf::from("target/nonexistent-roost-plugin-roles"),
            ..RoostConfig::default()
        };
        let broker = RoostBroker::with_shared_store(store.clone(), config);
        let host: Arc<dyn ThreadHost> = Arc::new(FakeThreadHost::new());
        let orchestrator = Arc::new(AgentOrchestrator::new(
            store,
            PathBuf::from("target/nonexistent-roost-plugin-roles"),
            host,
        ));
        (broker, orchestrator)
    }

    fn test_server() -> RoostMcpServer {
        let (broker, orchestrator) = test_services();
        RoostMcpServer::with_orchestrator(broker, orchestrator)
    }

    #[tokio::test]
    async fn managed_agent_routes_create_bind_and_queue() {
        let (broker, orchestrator) = test_services();
        let app = router(broker, orchestrator, "test-token".to_owned());

        let created = send_request(
            &app,
            Method::POST,
            "/api/mcp/call",
            Some(serde_json::json!({
                "name": "roost__create_agent",
                "arguments": { "id": "kiwi", "autostart": false }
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
                "to": "kiwi",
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
    }

    #[tokio::test]
    async fn http_routes_serve_roost_state_notifications_requeue_and_mcp() {
        let (broker, orchestrator) = test_services();
        let app = router(broker, orchestrator, "test-token".to_owned());

        let assumed = send_request(
            &app,
            Method::POST,
            "/api/mcp/call",
            Some(serde_json::json!({ "name": "roost__assume_role", "arguments": { "role": "plugin-test" } })),
        )
        .await;
        assert_eq!(assumed.status(), StatusCode::OK);
        assert_eq!(json_body(assumed).await["result"]["role"], "plugin-test");

        let notified = send_request(
            &app,
            Method::POST,
            "/api/notify",
            Some(serde_json::json!({ "to": "plugin-test", "body": "hello" })),
        )
        .await;
        assert_eq!(notified.status(), StatusCode::OK);
        let notified = json_body(notified).await;
        assert_eq!(notified["hop"], 0);
        assert_eq!(notified["needs_human"], false);

        let state = send_request(&app, Method::GET, "/api/state", None).await;
        let state = json_body(state).await;
        assert_eq!(state["agents"][0]["role"], "plugin-test");
        assert_eq!(state["messages"][0]["recipient"], "plugin-test");
        assert_eq!(state["messages"][0]["state"], "unread");

        let requeued = send_request(
            &app,
            Method::POST,
            "/api/requeue",
            Some(serde_json::json!({ "role": "plugin-test" })),
        )
        .await;
        assert_eq!(json_body(requeued).await["requeued"], 0);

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

        let spa_route = send_request(&app, Method::GET, "/roost/dashboard", None).await;
        assert_eq!(spa_route.status(), StatusCode::OK);

        let unauthorized_roles = send_request(
            &app,
            Method::POST,
            "/api/plugin/invoke",
            Some(serde_json::json!({ "operation": "list_roles", "input": {} })),
        )
        .await;
        assert_eq!(unauthorized_roles.status(), StatusCode::UNAUTHORIZED);

        let roles = send_authorized_request(
            &app,
            Method::POST,
            "/api/plugin/invoke",
            Some(serde_json::json!({ "operation": "list_roles", "input": {} })),
            "test-token",
        )
        .await;
        assert_eq!(json_body(roles).await["result"]["roles"][0]["role"], "plugin-test");
        let bridged_state = send_authorized_request(
            &app,
            Method::POST,
            "/api/plugin/invoke",
            Some(serde_json::json!({ "operation": "state", "input": null })),
            "test-token",
        )
        .await;
        assert_eq!(json_body(bridged_state).await["result"]["agents"][0]["role"], "plugin-test");
        let bridged_notify = send_authorized_request(
            &app,
            Method::POST,
            "/api/plugin/invoke",
            Some(serde_json::json!({
                "operation": "notify",
                "input": { "from": "message-board", "to": "plugin-test", "subject": "board", "body": "bridge" }
            })),
            "test-token",
        )
        .await;
        assert_eq!(json_body(bridged_notify).await["result"]["hop"], 0);
    }

    #[tokio::test]
    async fn mcp_calls_preserve_existing_response_shapes() {
        let server = test_server();
        let assumed = dispatch_mcp_call(&server, "roost__assume_role", serde_json::json!({ "role": "plugin-test" }))
            .await
            .unwrap();
        assert_eq!(assumed["role"], "plugin-test");
        assert!(assumed["token"].as_str().is_some());
        assert!(assumed["charter"].as_str().is_some());
        assert_eq!(assumed["unread_count"], 0);
        let token = assumed["token"].as_str().unwrap();

        let sent = dispatch_mcp_call(
            &server,
            "roost__send_message",
            serde_json::json!({ "token": token, "to": "plugin-test", "body": "hello" }),
        )
        .await
        .unwrap();
        assert_eq!(sent["hop"], 0);
        assert_eq!(sent["needs_human"], false);

        let waited = dispatch_mcp_call(
            &server,
            "roost__wait_for_messages",
            serde_json::json!({ "token": token, "timeout_ms": 100 }),
        )
        .await
        .unwrap();
        assert_eq!(waited["status"], "messages");
        assert_eq!(waited["messages"][0]["body"], "hello");
        let message_id = waited["messages"][0]["id"].as_i64().unwrap();

        let acked = dispatch_mcp_call(
            &server,
            "roost__ack",
            serde_json::json!({ "token": token, "ids": [message_id] }),
        )
        .await
        .unwrap();
        assert_eq!(acked["acked"], 1);

        let read = dispatch_mcp_call(&server, "roost__read_messages", serde_json::json!({ "token": token }))
            .await
            .unwrap();
        assert_eq!(read["messages"][0]["state"], "acked");

        let released = dispatch_mcp_call(&server, "roost__release_role", serde_json::json!({ "token": token }))
            .await
            .unwrap();
        assert_eq!(released["released"], true);

        let agents = dispatch_mcp_call(&server, "roost__list_agents", serde_json::json!({}))
            .await
            .unwrap();
        assert_eq!(agents["agents"][0]["role"], "plugin-test");
        let roles = dispatch_mcp_call(&server, "roost__list_roles", serde_json::json!({}))
            .await
            .unwrap();
        assert_eq!(roles["roles"][0]["role"], "plugin-test");
    }

    #[tokio::test]
    async fn mcp_tool_catalog_lists_namespaced_roost_tools() {
        let Json(catalog) = mcp_tools_endpoint().await;
        let names = catalog.tools.iter().map(|tool| tool.name.as_str()).collect::<Vec<_>>();
        for expected in [
            "roost__assume_role",
            "roost__wait_for_messages",
            "roost__send_message",
            "roost__ack",
            "roost__read_messages",
            "roost__release_role",
            "roost__list_agents",
            "roost__list_roles",
            "roost__create_agent",
            "roost__list_managed_agents",
            "roost__start_agent",
            "roost__stop_agent",
            "roost__remove_agent",
            "roost__send_to_agent",
            "roost__read_notifications",
        ] {
            assert!(names.contains(&expected), "missing tool descriptor {expected}");
        }
        let wait = catalog
            .tools
            .iter()
            .find(|tool| tool.name == "roost__wait_for_messages")
            .unwrap();
        let required = wait.input_schema["required"].as_array().unwrap();
        assert!(required.iter().any(|field| field == "token"));
        assert!(!required.iter().any(|field| field == "timeout_ms"));
    }

    #[tokio::test]
    async fn mcp_calls_reject_unknown_tools_and_invalid_arguments() {
        let server = test_server();
        let unknown = dispatch_mcp_call(&server, "not__a_tool", serde_json::json!({})).await;
        assert_eq!(unknown.unwrap_err(), "unknown Roost tool: not__a_tool");

        let invalid = dispatch_mcp_call(&server, "roost__assume_role", serde_json::json!({})).await;
        assert!(invalid.unwrap_err().contains("invalid tool arguments"));
    }
}
