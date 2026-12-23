mod assets;

use std::{convert::Infallible, net::SocketAddr, path::PathBuf};

use anyhow::{Context, Result, bail};
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    routing::{get, post},
};
use clap::Parser;
use futures_util::stream::{self, Stream};
use rmcp::handler::server::wrapper::Parameters;
use roost_broker::RoostBroker;
use roost_core::RoostConfig;
use roost_mcp::{
    AckRequest, AssumeRoleRequest, ListAgentsRequest, ListRolesRequest, ReadMessagesRequest, ReleaseRoleRequest, RoostMcpServer,
    SendMessageRequest, WaitForMessagesRequest,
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
    #[arg(long, env = "ROOST_PLUGIN_LISTEN_ADDR", default_value = "127.0.0.1:0")]
    listen_address: SocketAddr,
}

#[derive(Clone)]
struct AppState {
    broker: RoostBroker,
    mcp: RoostMcpServer,
}

#[derive(Serialize)]
struct StateResponse {
    agents: Vec<roost_broker::AgentStatus>,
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
}

#[derive(Serialize)]
struct NotifyResponse {
    id: i64,
    hop: u32,
    needs_human: bool,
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

#[derive(Serialize)]
struct McpCallResponse {
    result: Option<Value>,
    error: Option<String>,
}

fn router(broker: RoostBroker) -> Router {
    let state = AppState {
        mcp: RoostMcpServer::new(broker.clone()),
        broker,
    };

    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/api/state", get(state_endpoint))
        .route("/api/notify", post(notify_endpoint))
        .route("/api/requeue", post(requeue_endpoint))
        .route("/api/events", get(events_endpoint))
        .route("/api/mcp/call", post(mcp_call_endpoint))
        .fallback(assets::fallback)
        .with_state(state)
}

async fn state_endpoint(State(state): State<AppState>) -> Result<Json<StateResponse>, (StatusCode, String)> {
    let agents = state.broker.list_agents().map_err(internal_error)?;
    let messages = state.broker.recent_entries(Some(100)).map_err(internal_error)?;
    Ok(Json(StateResponse { agents, messages }))
}

fn changed_events(receiver: broadcast::Receiver<()>) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold(receiver, |mut receiver| async move {
        loop {
            match receiver.recv().await {
                Ok(()) => return Some((Ok(Event::default().data("changed")), receiver)),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    })
}

async fn events_endpoint(State(state): State<AppState>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    Sse::new(changed_events(state.broker.subscribe())).keep_alive(KeepAlive::default())
}

async fn notify_endpoint(
    State(state): State<AppState>,
    Json(request): Json<NotifyRequest>,
) -> Result<Json<NotifyResponse>, (StatusCode, String)> {
    let from = request.from.unwrap_or_else(|| "human".to_owned());
    let sent = state
        .broker
        .send_from_system(&from, &request.to, &request.subject, &request.body, request.reply_to)
        .map_err(notify_error)?;
    Ok(Json(NotifyResponse {
        id: sent.id,
        hop: sent.hop,
        needs_human: sent.needs_human,
    }))
}

async fn requeue_endpoint(
    State(state): State<AppState>,
    Json(request): Json<RequeueRequest>,
) -> Result<Json<RequeueResponse>, (StatusCode, String)> {
    let requeued = state.broker.requeue_held(&request.role).map_err(notify_error)?;
    Ok(Json(RequeueResponse { requeued }))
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
    let store =
        SqliteStore::open(&args.state_path).with_context(|| format!("open roost store at {}", args.state_path.display()))?;
    let broker = RoostBroker::new(
        store,
        RoostConfig {
            roles_dir: args.roles_dir,
            max_hops: args.max_hops,
            token_idle_timeout_secs: args.token_idle_timeout_secs,
        },
    );

    let listener = tokio::net::TcpListener::bind(args.listen_address)
        .await
        .with_context(|| format!("bind Roost plugin at {}", args.listen_address))?;
    let port = listener.local_addr()?.port();
    println!("CT_PLUGIN_READY 1 {port}");
    use std::io::Write;
    std::io::stdout().flush().context("flush plugin readiness")?;

    axum::serve(listener, router(broker)).await.context("serve Roost plugin")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request, Response},
    };
    use roost_core::RoostConfig;
    use roost_store::SqliteStore;
    use tower::ServiceExt;

    async fn send_request(app: &Router, method: Method, uri: &str, body: Option<Value>) -> Response<axum::body::Body> {
        let mut request = Request::builder().method(method).uri(uri);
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

    fn test_server() -> RoostMcpServer {
        let broker = RoostBroker::new(
            SqliteStore::open_in_memory().unwrap(),
            RoostConfig {
                roles_dir: PathBuf::from("target/nonexistent-roost-plugin-roles"),
                ..RoostConfig::default()
            },
        );
        RoostMcpServer::new(broker)
    }

    #[tokio::test]
    async fn http_routes_serve_roost_state_notifications_requeue_and_mcp() {
        let broker = RoostBroker::new(
            SqliteStore::open_in_memory().unwrap(),
            RoostConfig {
                roles_dir: PathBuf::from("target/nonexistent-roost-plugin-roles"),
                ..RoostConfig::default()
            },
        );
        let app = router(broker);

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
    async fn mcp_calls_reject_unknown_tools_and_invalid_arguments() {
        let server = test_server();
        let unknown = dispatch_mcp_call(&server, "not__a_tool", serde_json::json!({})).await;
        assert_eq!(unknown.unwrap_err(), "unknown Roost tool: not__a_tool");

        let invalid = dispatch_mcp_call(&server, "roost__assume_role", serde_json::json!({})).await;
        assert!(invalid.unwrap_err().contains("invalid tool arguments"));
    }
}
