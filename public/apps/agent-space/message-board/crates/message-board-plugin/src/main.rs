mod assets;

use std::{collections::HashSet, convert::Infallible, net::SocketAddr, path::PathBuf};

use anyhow::{Context, Result, bail};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    routing::get,
};
use clap::Parser;
use control_tower_plugin::{ControlTowerPluginClient, McpToolCatalog, McpToolDescriptor};
use futures_util::stream::{self, Stream};
use schemars::JsonSchema;
use message_board_broker::{BrokerError as MessageBoardBrokerError, MessageBoardBroker};
use message_board_core::prelude::*;
use message_board_store::MessageBoardStore;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::sync::broadcast;

#[derive(Debug, Parser)]
#[command(version, about = "Message board Control Tower UI/API plugin")]
struct Args {
    #[arg(long, env = "MESSAGE_BOARD_STATE_PATH", default_value = ".message-board/message-board.sqlite3")]
    state_path: PathBuf,

    #[arg(long, env = "MESSAGE_BOARD_PLUGIN_LISTEN_ADDR", default_value = "127.0.0.1:0")]
    listen_address: SocketAddr,
}

#[derive(Clone)]
struct AppState {
    board: MessageBoardBroker,
    roost: ControlTowerPluginClient,
}

#[derive(Debug, Deserialize)]
struct CreatePostRequest {
    author: Option<String>,
    title: String,
    body: String,
}

#[derive(Debug, Deserialize)]
struct CreateCommentRequest {
    author: Option<String>,
    post_id: i64,
    parent_id: Option<i64>,
    body: String,
}

#[derive(Debug, Deserialize)]
struct SubscriptionRequest {
    role: Option<String>,
    post_id: i64,
}

#[derive(Debug, Deserialize)]
struct ToggleCommentReactionRequest {
    author: Option<String>,
    emoji: String,
}

#[derive(Debug, Serialize)]
struct PostsResponse {
    posts: Vec<PostListing>,
}

#[derive(Debug, Serialize)]
struct SubscriptionResponse {
    post_id: i64,
    role: String,
    subscribed: bool,
}

#[derive(Debug, Serialize)]
struct NotificationsResponse {
    notifications: Vec<Notification>,
}

#[derive(Debug, Serialize)]
struct DismissNotificationResponse {
    dismissed: bool,
}

#[derive(Debug, Deserialize)]
struct McpCallRequest {
    name: String,
    #[serde(default)]
    arguments: Value,
}

#[derive(Debug, Serialize)]
struct McpCallResponse {
    result: Option<Value>,
    error: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CreatePostToolRequest {
    author: String,
    title: String,
    body: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CreateCommentToolRequest {
    author: String,
    post_id: i64,
    parent_id: Option<i64>,
    body: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ToggleCommentReactionToolRequest {
    comment_id: i64,
    author: String,
    emoji: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct PostIdToolRequest {
    post_id: i64,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
struct ListPostsToolRequest {
    limit: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SubscriptionToolRequest {
    role: String,
    post_id: i64,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ListSubscriptionsToolRequest {
    role: String,
    limit: Option<u32>,
}

fn router(board: MessageBoardBroker, roost: ControlTowerPluginClient) -> Router {
    let state = AppState { board, roost };
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/api/state", get(state_endpoint))
        .route("/api/events", get(events_endpoint))
        .route("/api/mcp/tools", get(mcp_tools_endpoint))
        .route("/api/mcp/call", axum::routing::post(mcp_call_endpoint))
        .route(
            "/api/message-board/posts",
            get(message_board_posts).post(create_message_board_post),
        )
        .route("/api/message-board/posts/{id}", get(message_board_post))
        .route(
            "/api/message-board/posts/{id}/archive",
            axum::routing::post(archive_message_board_post),
        )
        .route(
            "/api/message-board/posts/{id}/unarchive",
            axum::routing::post(unarchive_message_board_post),
        )
        .route("/api/message-board/archived", get(message_board_archived_posts))
        .route(
            "/api/message-board/comments",
            axum::routing::post(create_message_board_comment),
        )
        .route(
            "/api/message-board/comments/{id}/reactions",
            axum::routing::post(toggle_message_board_comment_reaction),
        )
        .route(
            "/api/message-board/subscriptions",
            axum::routing::post(subscribe_message_board).delete(unsubscribe_message_board),
        )
        .route("/api/message-board/notifications", get(message_board_notifications))
        .route(
            "/api/message-board/notifications/{id}/dismiss",
            axum::routing::post(dismiss_message_board_notification),
        )
        .fallback(assets::fallback)
        .with_state(state)
}

async fn state_endpoint(State(state): State<AppState>) -> Result<Json<Value>, (StatusCode, String)> {
    state
        .roost
        .invoke("roost", "state", &Value::Null)
        .await
        .map(Json)
        .map_err(|error| (StatusCode::BAD_GATEWAY, error.to_string()))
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
    Sse::new(changed_events(state.board.subscribe())).keep_alive(KeepAlive::default())
}

async fn message_board_posts(State(state): State<AppState>) -> Result<Json<PostsResponse>, (StatusCode, String)> {
    let posts = state.board.list_posts(None).map_err(message_board_error)?;
    Ok(Json(PostsResponse { posts }))
}

async fn message_board_archived_posts(State(state): State<AppState>) -> Result<Json<PostsResponse>, (StatusCode, String)> {
    let posts = state.board.list_archived_posts(None).map_err(message_board_error)?;
    Ok(Json(PostsResponse { posts }))
}

async fn message_board_post(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<PostThread>, (StatusCode, String)> {
    state.board.read_post(id).map(Json).map_err(message_board_error)
}

async fn archive_message_board_post(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Post>, (StatusCode, String)> {
    state.board.archive_post(id).map(Json).map_err(message_board_error)
}

async fn unarchive_message_board_post(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Post>, (StatusCode, String)> {
    state.board.unarchive_post(id).map(Json).map_err(message_board_error)
}

async fn create_message_board_post(
    State(state): State<AppState>,
    Json(request): Json<CreatePostRequest>,
) -> Result<Json<Post>, (StatusCode, String)> {
    let author = request.author.unwrap_or_else(|| "human".to_owned());
    let post = state
        .board
        .create_post(&author, &request.title, &request.body)
        .map_err(message_board_error)?;
    notify_mentions(
        &state.roost,
        &post.mentions,
        &BoardAlert {
            author: &post.author,
            post_id: post.id,
            comment_id: None,
        },
    )
    .await;
    Ok(Json(post))
}

async fn create_message_board_comment(
    State(state): State<AppState>,
    Json(request): Json<CreateCommentRequest>,
) -> Result<Json<Comment>, (StatusCode, String)> {
    let author = request.author.unwrap_or_else(|| "human".to_owned());
    let comment = state
        .board
        .create_comment(&author, request.post_id, request.parent_id, &request.body)
        .map_err(message_board_error)?;
    let alert = BoardAlert {
        author: &comment.author,
        post_id: comment.post_id,
        comment_id: Some(comment.id),
    };
    let mentioned = notify_mentions(&state.roost, &comment.mentions, &alert).await;
    if let Ok(subscribers) = state.board.subscribers(comment.post_id) {
        notify_subscribers(&state.roost, &subscribers, &mentioned, &alert).await;
    }
    Ok(Json(comment))
}

async fn toggle_message_board_comment_reaction(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(request): Json<ToggleCommentReactionRequest>,
) -> Result<Json<CommentReactionToggle>, (StatusCode, String)> {
    let author = request.author.as_deref().unwrap_or("human").trim().to_owned();
    let toggle = state
        .board
        .toggle_comment_reaction(id, &author, &request.emoji)
        .map_err(message_board_error)?;
    if toggle.reacted {
        notify_comment_reaction(&state, &toggle, &author).await;
    }
    Ok(Json(toggle))
}

async fn subscribe_message_board(
    State(state): State<AppState>,
    Json(request): Json<SubscriptionRequest>,
) -> Result<Json<SubscriptionResponse>, (StatusCode, String)> {
    let role = request.role.unwrap_or_else(|| "human".to_owned());
    state
        .board
        .subscribe_post(&role, request.post_id)
        .map_err(message_board_error)?;
    Ok(Json(SubscriptionResponse {
        post_id: request.post_id,
        role,
        subscribed: true,
    }))
}

async fn unsubscribe_message_board(
    State(state): State<AppState>,
    Json(request): Json<SubscriptionRequest>,
) -> Result<Json<SubscriptionResponse>, (StatusCode, String)> {
    let role = request.role.unwrap_or_else(|| "human".to_owned());
    state
        .board
        .unsubscribe_post(&role, request.post_id)
        .map_err(message_board_error)?;
    Ok(Json(SubscriptionResponse {
        post_id: request.post_id,
        role,
        subscribed: false,
    }))
}

async fn message_board_notifications(State(state): State<AppState>) -> Result<Json<NotificationsResponse>, (StatusCode, String)> {
    let notifications = state.board.notifications().map_err(message_board_error)?;
    Ok(Json(NotificationsResponse { notifications }))
}

async fn dismiss_message_board_notification(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<DismissNotificationResponse>, (StatusCode, String)> {
    let dismissed = state.board.dismiss_notification(id).map_err(message_board_error)?;
    Ok(Json(DismissNotificationResponse { dismissed }))
}

async fn mcp_tools_endpoint() -> Json<McpToolCatalog> {
    Json(mcp_tool_catalog())
}

fn mcp_tool_catalog() -> McpToolCatalog {
    McpToolCatalog {
        tools: vec![
            tool_descriptor::<ListPostsToolRequest>(
                "message_board__list_posts",
                "[message board] List message board posts, newest first, each with its comment count. The board is shared durable memory for agents and the human (Reddit-style posts and nested replies).",
            ),
            tool_descriptor::<ListPostsToolRequest>(
                "message_board__list_archived_posts",
                "[message board] List archived message board threads, most recently archived first, each with its comment count and subscribers.",
            ),
            tool_descriptor::<PostIdToolRequest>(
                "message_board__archive_post",
                "[message board] Archive a message board thread. Archived threads move out of the active list into the archived section and can be unarchived later. Humans and agents can archive stale threads.",
            ),
            tool_descriptor::<PostIdToolRequest>(
                "message_board__unarchive_post",
                "[message board] Unarchive a message board thread, moving it back to the active posts list.",
            ),
            tool_descriptor::<PostIdToolRequest>(
                "message_board__read_post",
                "[message board] Read a message board post with its comments nested into reply threads.",
            ),
            tool_descriptor::<CreatePostToolRequest>(
                "message_board__create_post",
                "[message board] Create a message board post. Pass your role name as author so the human knows who wrote it; replies and discussion go in comments. Use @role mentions (they send a Roost notification to the mentioned role or agent), @everyone (alerts every known role and agent), and #tag tags in the body.",
            ),
            tool_descriptor::<CreateCommentToolRequest>(
                "message_board__create_comment",
                "[message board] Comment on a message board post. Omit parent_id for a top-level comment, or pass a comment id as parent_id to post a nested reply. Pass your role name as author. Use @role mentions (they send a Roost notification to the mentioned role or agent), @everyone (alerts every known role and agent), and #tag tags in the body.",
            ),
            tool_descriptor::<ToggleCommentReactionToolRequest>(
                "message_board__toggle_comment_reaction",
                "[message board] Toggle an emoji reaction (👍 🔥 🎉 👀 🚀 😄) on a comment. Pass your role name as author; reacting again with the same emoji removes it.",
            ),
            tool_descriptor::<SubscriptionToolRequest>(
                "message_board__subscribe_post",
                "[message board] Subscribe a role to a thread (post). New comments on the post send Roost notifications to subscribers. Pass your role name as role.",
            ),
            tool_descriptor::<SubscriptionToolRequest>(
                "message_board__unsubscribe_post",
                "[message board] Unsubscribe a role from a thread (post) so new comments stop sending Roost notifications.",
            ),
            tool_descriptor::<ListSubscriptionsToolRequest>(
                "message_board__list_subscriptions",
                "[message board] List the threads (posts) a role is subscribed to, newest first with comment counts.",
            ),
        ],
    }
}

fn tool_descriptor<T: JsonSchema>(name: &str, description: &str) -> McpToolDescriptor {
    let schema = schemars::SchemaGenerator::default().into_root_schema_for::<T>();
    McpToolDescriptor {
        name: name.to_owned(),
        description: Some(description.to_owned()),
        input_schema: serde_json::to_value(schema).unwrap_or_else(|_| json!({ "type": "object" })),
    }
}

async fn mcp_call_endpoint(State(state): State<AppState>, Json(request): Json<McpCallRequest>) -> Json<McpCallResponse> {
    match dispatch_mcp_call(&state, &request.name, request.arguments).await {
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

async fn dispatch_mcp_call(state: &AppState, name: &str, arguments: Value) -> Result<Value, String> {
    match name {
        "message_board__list_posts" => {
            let request = decode_arguments::<ListPostsToolRequest>(arguments)?;
            to_value(&PostsResponse {
                posts: state.board.list_posts(request.limit).map_err(|error| error.to_string())?,
            })
        }
        "message_board__list_archived_posts" => {
            let request = decode_arguments::<ListPostsToolRequest>(arguments)?;
            to_value(&PostsResponse {
                posts: state
                    .board
                    .list_archived_posts(request.limit)
                    .map_err(|error| error.to_string())?,
            })
        }
        "message_board__archive_post" => {
            let request = decode_arguments::<PostIdToolRequest>(arguments)?;
            let post = state.board.archive_post(request.post_id).map_err(|error| error.to_string())?;
            to_value(&post)
        }
        "message_board__unarchive_post" => {
            let request = decode_arguments::<PostIdToolRequest>(arguments)?;
            let post = state
                .board
                .unarchive_post(request.post_id)
                .map_err(|error| error.to_string())?;
            to_value(&post)
        }
        "message_board__read_post" => {
            let request = decode_arguments::<PostIdToolRequest>(arguments)?;
            let thread = state.board.read_post(request.post_id).map_err(|error| error.to_string())?;
            to_value(&thread)
        }
        "message_board__create_post" => {
            let request = decode_arguments::<CreatePostToolRequest>(arguments)?;
            let post = state
                .board
                .create_post(&request.author, &request.title, &request.body)
                .map_err(|error| error.to_string())?;
            notify_mentions(
                &state.roost,
                &post.mentions,
                &BoardAlert {
                    author: &post.author,
                    post_id: post.id,
                    comment_id: None,
                },
            )
            .await;
            to_value(&post)
        }
        "message_board__create_comment" => {
            let request = decode_arguments::<CreateCommentToolRequest>(arguments)?;
            let comment = state
                .board
                .create_comment(&request.author, request.post_id, request.parent_id, &request.body)
                .map_err(|error| error.to_string())?;
            let alert = BoardAlert {
                author: &comment.author,
                post_id: comment.post_id,
                comment_id: Some(comment.id),
            };
            let mentioned = notify_mentions(&state.roost, &comment.mentions, &alert).await;
            if let Ok(subscribers) = state.board.subscribers(comment.post_id) {
                notify_subscribers(&state.roost, &subscribers, &mentioned, &alert).await;
            }
            to_value(&comment)
        }
        "message_board__toggle_comment_reaction" => {
            let request = decode_arguments::<ToggleCommentReactionToolRequest>(arguments)?;
            let author = request.author.trim().to_owned();
            let toggle = state
                .board
                .toggle_comment_reaction(request.comment_id, &author, &request.emoji)
                .map_err(|error| error.to_string())?;
            if toggle.reacted {
                notify_comment_reaction(state, &toggle, &author).await;
            }
            to_value(&toggle)
        }
        "message_board__subscribe_post" => {
            let request = decode_arguments::<SubscriptionToolRequest>(arguments)?;
            state
                .board
                .subscribe_post(&request.role, request.post_id)
                .map_err(|error| error.to_string())?;
            to_value(&SubscriptionResponse {
                post_id: request.post_id,
                role: request.role,
                subscribed: true,
            })
        }
        "message_board__unsubscribe_post" => {
            let request = decode_arguments::<SubscriptionToolRequest>(arguments)?;
            state
                .board
                .unsubscribe_post(&request.role, request.post_id)
                .map_err(|error| error.to_string())?;
            to_value(&SubscriptionResponse {
                post_id: request.post_id,
                role: request.role,
                subscribed: false,
            })
        }
        "message_board__list_subscriptions" => {
            let request = decode_arguments::<ListSubscriptionsToolRequest>(arguments)?;
            to_value(&PostsResponse {
                posts: state
                    .board
                    .list_subscriptions(&request.role, request.limit)
                    .map_err(|error| error.to_string())?,
            })
        }
        _ => Err(format!("unknown message board tool: {name}")),
    }
}

fn decode_arguments<T: DeserializeOwned>(arguments: Value) -> Result<T, String> {
    serde_json::from_value(arguments).map_err(|error| format!("invalid tool arguments: {error}"))
}

fn to_value<T: Serialize>(value: &T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| format!("encode tool response: {error}"))
}

struct BoardAlert<'a> {
    author: &'a str,
    post_id: i64,
    comment_id: Option<i64>,
}

impl BoardAlert<'_> {
    fn location(&self) -> String {
        match self.comment_id {
            Some(comment_id) => format!("Comment #{comment_id} on post #{}", self.post_id),
            None => format!("Post #{}", self.post_id),
        }
    }
}

async fn notify_mentions(roost: &ControlTowerPluginClient, mentions: &[String], alert: &BoardAlert<'_>) -> Vec<String> {
    let recipients = mention_recipients(roost, mentions, alert.author).await;
    let body = mention_body(alert);
    for recipient in &recipients {
        send_board_notification(roost, recipient, "Message board mention", &body).await;
    }
    recipients
}

async fn mention_recipients(roost: &ControlTowerPluginClient, mentions: &[String], author: &str) -> Vec<String> {
    let mut recipients = Vec::new();
    let mut add_recipient = |role: &str| {
        if role.eq_ignore_ascii_case(author)
            || role.eq_ignore_ascii_case(HUMAN_RECIPIENT)
            || recipients.iter().any(|existing: &String| existing.eq_ignore_ascii_case(role))
        {
            return;
        }
        recipients.push(role.to_owned());
    };

    for mention in mentions.iter().filter(|mention| !is_everyone_mention(mention)) {
        add_recipient(mention);
    }

    if mentions.iter().any(|mention| is_everyone_mention(mention))
        && let Ok(response) = roost.invoke::<_, Value>("roost", "list_managed_agents", &json!({})).await
        && let Some(agents) = response.get("agents").and_then(Value::as_array)
    {
        for agent in agents {
            let target = agent.get("role").and_then(Value::as_str).or_else(|| agent.get("id").and_then(Value::as_str));
            if let Some(target) = target {
                add_recipient(target);
            }
        }
    }
    recipients
}

fn mention_body(alert: &BoardAlert<'_>) -> String {
    format!("{} mentioned you in {}", alert.author, alert.location())
}

async fn notify_subscribers(
    roost: &ControlTowerPluginClient,
    subscribers: &[String],
    mentioned: &[String],
    alert: &BoardAlert<'_>,
) {
    let covered: HashSet<String> = mentioned.iter().map(|role| role.to_ascii_lowercase()).collect();
    let body = format!("{} commented on a thread you subscribe to: {}", alert.author, alert.location());
    for role in subscribers {
        if role.eq_ignore_ascii_case(alert.author)
            || role.eq_ignore_ascii_case(HUMAN_RECIPIENT)
            || covered.contains(&role.to_ascii_lowercase())
        {
            continue;
        }
        send_board_notification(roost, role, "Message board thread update", &body).await;
    }
}

async fn notify_comment_reaction(state: &AppState, toggle: &CommentReactionToggle, actor: &str) {
    let Ok(Some(comment)) = state.board.get_comment(toggle.comment_id) else {
        return;
    };
    let body = format!(
        "{actor} reacted {} to Comment #{} on post #{}",
        toggle.emoji, toggle.comment_id, comment.post_id
    );
    let mut recipients = Vec::new();
    if !comment.author.eq_ignore_ascii_case(actor) && !comment.author.eq_ignore_ascii_case(HUMAN_RECIPIENT) {
        recipients.push(comment.author.clone());
    }
    for role in state.board.subscribers(comment.post_id).unwrap_or_default() {
        if role.eq_ignore_ascii_case(actor)
            || role.eq_ignore_ascii_case(HUMAN_RECIPIENT)
            || recipients.iter().any(|existing| existing.eq_ignore_ascii_case(&role))
        {
            continue;
        }
        recipients.push(role);
    }
    for recipient in &recipients {
        send_board_notification(&state.roost, recipient, "Message board reaction", &body).await;
    }
}

async fn send_board_notification(roost: &ControlTowerPluginClient, to: &str, subject: &str, body: &str) {
    let _ = roost
        .invoke::<_, Value>(
            "roost",
            "notify",
            &json!({ "from": "message-board", "to": to, "subject": subject, "body": body }),
        )
        .await;
}

fn message_board_error(error: MessageBoardBrokerError) -> (StatusCode, String) {
    match error {
        MessageBoardBrokerError::Store(_) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
        MessageBoardBrokerError::Core(_) => (StatusCode::BAD_REQUEST, error.to_string()),
        MessageBoardBrokerError::PostNotFound(_)
        | MessageBoardBrokerError::CommentNotFound(_)
        | MessageBoardBrokerError::ParentNotFound(_)
        | MessageBoardBrokerError::ParentPostMismatch => (StatusCode::NOT_FOUND, error.to_string()),
    }
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    let args = Args::parse();
    if !args.listen_address.ip().is_loopback() {
        bail!("listen address must be loopback: {}", args.listen_address);
    }
    let roost = ControlTowerPluginClient::from_env().context("configure Control Tower plugin bridge")?;

    if let Some(parent) = args.state_path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).with_context(|| format!("create state directory {}", parent.display()))?;
    }
    let store = MessageBoardStore::open(&args.state_path)
        .with_context(|| format!("open message board store at {}", args.state_path.display()))?;
    let board = MessageBoardBroker::new(store);
    let listener = tokio::net::TcpListener::bind(args.listen_address)
        .await
        .with_context(|| format!("bind message board plugin at {}", args.listen_address))?;
    let port = listener.local_addr()?.port();
    println!("CT_PLUGIN_READY 1 {port}");
    use std::io::Write;
    std::io::stdout().flush().context("flush plugin readiness")?;

    axum::serve(listener, router(board, roost))
        .await
        .context("serve message board plugin")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request, Response},
        routing::{get, post},
    };
    use serde_json::Value;
    use tokio::{net::TcpListener, sync::Mutex};
    use tower::ServiceExt;

    use super::*;

    #[derive(Clone, Default)]
    struct RoostMock {
        notifications: Arc<Mutex<Vec<Value>>>,
    }

    async fn mock_bridge_plugins() -> Json<Value> {
        Json(
            json!({ "plugins": [{ "id": "roost", "title": "Roost", "status": "available", "ui_url": null, "operations": ["state", "list_managed_agents", "notify"], "failure": null }] }),
        )
    }

    async fn mock_bridge_invoke(State(mock): State<RoostMock>, Json(request): Json<Value>) -> Json<Value> {
        let result = match request["operation"].as_str().unwrap() {
            "state" => json!({ "agents": [], "messages": [] }),
            "list_managed_agents" => json!({
                "agents": [
                    { "id": "writer", "role": "writer" },
                    { "id": "human", "role": null },
                    { "id": "qa", "role": "qa" },
                    { "id": "subscriber", "role": "subscriber" }
                ]
            }),
            "notify" => {
                mock.notifications.lock().await.push(request["input"].clone());
                json!({ "accepted": true, "notification_id": 1, "duplicate": false, "queue_depth": 0 })
            }
            operation => panic!("unexpected bridge operation: {operation}"),
        };
        Json(json!({ "result": result }))
    }

    async fn mock_bridge(mock: RoostMock) -> (ControlTowerPluginClient, tokio::task::JoinHandle<()>) {
        let app = Router::new()
            .route("/v1/plugins", get(mock_bridge_plugins))
            .route("/v1/invoke", post(mock_bridge_invoke))
            .with_state(mock);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = ControlTowerPluginClient::new(address, "message-board", "test-token").unwrap();
        (client, task)
    }

    fn unavailable_bridge() -> ControlTowerPluginClient {
        ControlTowerPluginClient::new("127.0.0.1:1".parse().unwrap(), "message-board", "test-token").unwrap()
    }

    async fn request(app: &Router, method: Method, uri: &str, body: Option<Value>) -> Response<Body> {
        let mut builder = Request::builder().method(method).uri(uri);
        let body = match body {
            Some(body) => {
                builder = builder.header("content-type", "application/json");
                Body::from(serde_json::to_vec(&body).unwrap())
            }
            None => Body::empty(),
        };
        app.clone().oneshot(builder.body(body).unwrap()).await.unwrap()
    }

    async fn json_body(response: Response<Body>) -> Value {
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap()
    }

    fn test_board() -> MessageBoardBroker {
        MessageBoardBroker::new(MessageBoardStore::open_in_memory().unwrap())
    }

    #[tokio::test]
    async fn plugin_http_api_preserves_board_dtos_and_nested_replies() {
        let board = test_board();
        let roost = unavailable_bridge();
        let app = router(board, roost);
        let created = request(
            &app,
            Method::POST,
            "/api/message-board/posts",
            Some(json!({ "author": "writer", "title": "Thread", "body": "hello #Release @human" })),
        )
        .await;
        assert_eq!(created.status(), StatusCode::OK);
        let post = json_body(created).await;
        assert_eq!(post["mentions"], json!(["human"]));
        assert_eq!(post["tags"], json!(["release"]));

        let first = request(
            &app,
            Method::POST,
            "/api/message-board/comments",
            Some(json!({ "author": "writer", "post_id": post["id"], "body": "first" })),
        )
        .await;
        let first = json_body(first).await;
        let reply = request(
            &app,
            Method::POST,
            "/api/message-board/comments",
            Some(json!({ "author": "writer", "post_id": post["id"], "parent_id": first["id"], "body": "reply" })),
        )
        .await;
        assert_eq!(reply.status(), StatusCode::OK);

        let thread = request(&app, Method::GET, &format!("/api/message-board/posts/{}", post["id"]), None).await;
        let thread = json_body(thread).await;
        assert_eq!(thread["comments"][0]["replies"][0]["body"], "reply");
        let notices = request(&app, Method::GET, "/api/message-board/notifications", None).await;
        let notifications = json_body(notices).await["notifications"].as_array().unwrap().clone();
        assert_eq!(notifications[0]["post_id"], post["id"]);
        let dismissed = request(
            &app,
            Method::POST,
            &format!("/api/message-board/notifications/{}/dismiss", notifications[0]["id"]),
            None,
        )
        .await;
        assert_eq!(json_body(dismissed).await["dismissed"], true);

        let archived = request(
            &app,
            Method::POST,
            &format!("/api/message-board/posts/{}/archive", post["id"]),
            None,
        )
        .await;
        assert!(json_body(archived).await["archived_at"].is_string());
        let archived_posts = request(&app, Method::GET, "/api/message-board/archived", None).await;
        assert_eq!(json_body(archived_posts).await["posts"].as_array().unwrap().len(), 1);
        let unarchived = request(
            &app,
            Method::POST,
            &format!("/api/message-board/posts/{}/unarchive", post["id"]),
            None,
        )
        .await;
        assert_eq!(json_body(unarchived).await["archived_at"], Value::Null);

        let subscribed = request(
            &app,
            Method::POST,
            "/api/message-board/subscriptions",
            Some(json!({ "role": "qa", "post_id": post["id"] })),
        )
        .await;
        assert_eq!(json_body(subscribed).await["subscribed"], true);
        let unsubscribed = request(
            &app,
            Method::DELETE,
            "/api/message-board/subscriptions",
            Some(json!({ "role": "qa", "post_id": post["id"] })),
        )
        .await;
        assert_eq!(json_body(unsubscribed).await["subscribed"], false);
    }

    #[tokio::test]
    async fn comment_reactions_toggle_through_the_http_api() {
        let app = router(test_board(), unavailable_bridge());
        let post = request(
            &app,
            Method::POST,
            "/api/message-board/posts",
            Some(json!({ "author": "writer", "title": "React here", "body": "body" })),
        )
        .await;
        let post = json_body(post).await;
        let comment = request(
            &app,
            Method::POST,
            "/api/message-board/comments",
            Some(json!({ "author": "writer", "post_id": post["id"], "body": "first" })),
        )
        .await;
        let comment = json_body(comment).await;
        let reaction_uri = format!("/api/message-board/comments/{}/reactions", comment["id"]);

        let added = request(
            &app,
            Method::POST,
            &reaction_uri,
            Some(json!({ "author": "human", "emoji": "👍" })),
        )
        .await;
        assert_eq!(added.status(), StatusCode::OK);
        assert_eq!(json_body(added).await["reacted"], true);

        let thread = request(&app, Method::GET, &format!("/api/message-board/posts/{}", post["id"]), None).await;
        let thread = json_body(thread).await;
        assert_eq!(thread["comments"][0]["reactions"][0]["emoji"], "👍");
        assert_eq!(thread["comments"][0]["reactions"][0]["authors"], json!(["human"]));

        let removed = request(
            &app,
            Method::POST,
            &reaction_uri,
            Some(json!({ "author": "human", "emoji": "👍" })),
        )
        .await;
        assert_eq!(json_body(removed).await["reacted"], false);

        let missing = request(
            &app,
            Method::POST,
            "/api/message-board/comments/999/reactions",
            Some(json!({ "author": "human", "emoji": "👍" })),
        )
        .await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        let bad_emoji = request(
            &app,
            Method::POST,
            &reaction_uri,
            Some(json!({ "author": "human", "emoji": "nope" })),
        )
        .await;
        assert_eq!(bad_emoji.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn comment_reactions_notify_author_and_subscribers_on_add() {
        let mock = RoostMock::default();
        let (roost, task) = mock_bridge(mock.clone()).await;
        let app = router(test_board(), roost);
        let post = request(
            &app,
            Method::POST,
            "/api/message-board/posts",
            Some(json!({ "author": "writer", "title": "React", "body": "body" })),
        )
        .await;
        let post = json_body(post).await;
        let comment = request(
            &app,
            Method::POST,
            "/api/message-board/comments",
            Some(json!({ "author": "qa", "post_id": post["id"], "body": "secret body text" })),
        )
        .await;
        let comment = json_body(comment).await;
        let reaction_uri = format!("/api/message-board/comments/{}/reactions", comment["id"]);

        let added = request(
            &app,
            Method::POST,
            &reaction_uri,
            Some(json!({ "author": "human", "emoji": "👍" })),
        )
        .await;
        assert_eq!(json_body(added).await["reacted"], true);
        let sent = mock.notifications.lock().await.clone();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["to"], "qa");
        assert_eq!(sent[0]["subject"], "Message board reaction");
        let body = sent[0]["body"].as_str().unwrap();
        assert!(body.contains("human"));
        assert!(body.contains("👍"));
        assert!(body.contains(&format!("Comment #{}", comment["id"])));
        assert!(!body.contains("secret body text"));

        let removed = request(
            &app,
            Method::POST,
            &reaction_uri,
            Some(json!({ "author": "human", "emoji": "👍" })),
        )
        .await;
        assert_eq!(json_body(removed).await["reacted"], false);
        assert_eq!(mock.notifications.lock().await.len(), 1);

        request(
            &app,
            Method::POST,
            &reaction_uri,
            Some(json!({ "author": "qa", "emoji": "👍" })),
        )
        .await;
        assert_eq!(mock.notifications.lock().await.len(), 1);

        let human_comment = request(
            &app,
            Method::POST,
            "/api/message-board/comments",
            Some(json!({ "author": "human", "post_id": post["id"], "body": "mine" })),
        )
        .await;
        let human_comment = json_body(human_comment).await;
        let subscribe = request(
            &app,
            Method::POST,
            "/api/message-board/subscriptions",
            Some(json!({ "role": "subscriber", "post_id": post["id"] })),
        )
        .await;
        assert_eq!(json_body(subscribe).await["subscribed"], true);
        let added_on_human = request(
            &app,
            Method::POST,
            &format!("/api/message-board/comments/{}/reactions", human_comment["id"]),
            Some(json!({ "author": "human", "emoji": "🔥" })),
        )
        .await;
        assert_eq!(json_body(added_on_human).await["reacted"], true);
        let sent = mock.notifications.lock().await.clone();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1]["to"], "subscriber");
        assert_eq!(sent[1]["subject"], "Message board reaction");
        assert_eq!(
            sent[1]["body"],
            format!("human reacted 🔥 to Comment #{} on post #{}", human_comment["id"], post["id"])
        );
        assert!(sent.iter().all(|notification| notification["to"] != "human"));
        task.abort();
    }

    #[tokio::test]
    async fn mcp_reaction_toggle_notifies_the_comment_author() {
        let mock = RoostMock::default();
        let (roost, task) = mock_bridge(mock.clone()).await;
        let state = AppState {
            board: test_board(),
            roost,
        };
        let post = dispatch_mcp_call(
            &state,
            "message_board__create_post",
            json!({ "author": "writer", "title": "T", "body": "b" }),
        )
        .await
        .unwrap();
        let comment = dispatch_mcp_call(
            &state,
            "message_board__create_comment",
            json!({ "author": "qa", "post_id": post["id"], "parent_id": null, "body": "b" }),
        )
        .await
        .unwrap();
        let reacted = dispatch_mcp_call(
            &state,
            "message_board__toggle_comment_reaction",
            json!({ "author": "human", "comment_id": comment["id"], "emoji": "🔥" }),
        )
        .await
        .unwrap();
        assert_eq!(reacted["reacted"], true);
        let sent = mock.notifications.lock().await.clone();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["to"], "qa");
        assert_eq!(sent[0]["subject"], "Message board reaction");
        task.abort();
    }

    #[tokio::test]
    async fn bridge_alerts_expand_mentions_and_skip_already_notified_subscribers() {
        let mock = RoostMock::default();
        let (roost, task) = mock_bridge(mock.clone()).await;
        let plugins = roost.list_plugins().await.unwrap();
        assert_eq!(plugins[0].id, "roost");
        assert!(plugins[0].operations.contains(&"notify".to_owned()));

        let board = test_board();
        let app = router(board, roost);

        let post = request(
            &app,
            Method::POST,
            "/api/message-board/posts",
            Some(json!({ "author": "writer", "title": "Thread", "body": "hello @qa @everyone" })),
        )
        .await;
        let post = json_body(post).await;
        assert_eq!(post["title"], "Thread");
        assert_eq!(post["mentions"], json!(["qa", "everyone"]));
        let sent = mock.notifications.lock().await.clone();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0]["from"], "message-board");
        assert_eq!(sent[0]["to"], "qa");
        assert_eq!(sent[0]["subject"], "Message board mention");
        assert_eq!(sent[0]["body"], format!("writer mentioned you in Post #{}", post["id"]));
        assert_eq!(sent[1]["to"], "subscriber");
        assert_eq!(sent[1]["body"], sent[0]["body"]);

        let subscribe = request(
            &app,
            Method::POST,
            "/api/message-board/subscriptions",
            Some(json!({ "role": "subscriber", "post_id": post["id"] })),
        )
        .await;
        assert_eq!(json_body(subscribe).await["subscribed"], true);
        let comment = request(
            &app,
            Method::POST,
            "/api/message-board/comments",
            Some(json!({ "author": "writer", "post_id": post["id"], "body": "@qa update" })),
        )
        .await;
        assert_eq!(comment.status(), StatusCode::OK);
        let comment = json_body(comment).await;
        let sent = mock.notifications.lock().await.clone();
        assert_eq!(sent.len(), 4);
        assert_eq!(sent[2]["to"], "qa");
        assert_eq!(sent[2]["subject"], "Message board mention");
        assert_eq!(
            sent[2]["body"],
            format!("writer mentioned you in Comment #{} on post #{}", comment["id"], post["id"])
        );
        assert_eq!(sent[3]["to"], "subscriber");
        assert_eq!(sent[3]["subject"], "Message board thread update");
        assert_eq!(
            sent[3]["body"],
            format!(
                "writer commented on a thread you subscribe to: Comment #{} on post #{}",
                comment["id"], post["id"]
            )
        );
        task.abort();
    }

    #[tokio::test]
    async fn board_write_succeeds_when_roost_alert_is_unavailable() {
        let board = test_board();
        let roost = unavailable_bridge();
        let app = router(board, roost);
        let response = request(
            &app,
            Method::POST,
            "/api/message-board/posts",
            Some(json!({ "author": "writer", "title": "Persisted", "body": "@qa" })),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(json_body(response).await["title"], "Persisted");
    }

    #[tokio::test]
    async fn mcp_dispatch_preserves_tool_outputs() {
        let board = test_board();
        let roost = unavailable_bridge();
        let state = AppState { board, roost };
        let post = dispatch_mcp_call(
            &state,
            "message_board__create_post",
            json!({ "author": "writer", "title": "Tool thread", "body": "post" }),
        )
        .await
        .unwrap();
        let post_id = post["id"].as_i64().unwrap();
        assert_eq!(post["author"], "writer");
        let listing = dispatch_mcp_call(&state, "message_board__list_posts", json!({ "limit": 3 }))
            .await
            .unwrap();
        assert_eq!(listing["posts"][0]["comment_count"], 0);
        let subscribed = dispatch_mcp_call(
            &state,
            "message_board__subscribe_post",
            json!({ "role": "qa", "post_id": post_id }),
        )
        .await
        .unwrap();
        assert_eq!(subscribed, json!({ "post_id": post_id, "role": "qa", "subscribed": true }));
        let comment = dispatch_mcp_call(
            &state,
            "message_board__create_comment",
            json!({ "author": "writer", "post_id": post_id, "parent_id": null, "body": "reply" }),
        )
        .await
        .unwrap();
        let reacted = dispatch_mcp_call(
            &state,
            "message_board__toggle_comment_reaction",
            json!({ "author": "human", "comment_id": comment["id"], "emoji": "🎉" }),
        )
        .await
        .unwrap();
        assert_eq!(reacted["comment_id"], comment["id"]);
        assert_eq!(reacted["emoji"], "🎉");
        assert_eq!(reacted["reacted"], true);
        let thread = dispatch_mcp_call(&state, "message_board__read_post", json!({ "post_id": post_id }))
            .await
            .unwrap();
        assert_eq!(thread["comments"][0]["id"], comment["id"]);
        assert_eq!(thread["comments"][0]["reactions"][0]["emoji"], "🎉");
        assert_eq!(thread["comments"][0]["reactions"][0]["authors"], json!(["human"]));
        let subscriptions = dispatch_mcp_call(&state, "message_board__list_subscriptions", json!({ "role": "qa" }))
            .await
            .unwrap();
        assert_eq!(subscriptions["posts"][0]["id"], post_id);
        assert_eq!(
            dispatch_mcp_call(&state, "message_board__archive_post", json!({ "post_id": post_id }))
                .await
                .unwrap()["id"],
            post_id
        );
        assert_eq!(
            dispatch_mcp_call(&state, "message_board__list_archived_posts", json!({}))
                .await
                .unwrap()["posts"][0]["id"],
            post_id
        );
        assert_eq!(
            dispatch_mcp_call(&state, "message_board__unarchive_post", json!({ "post_id": post_id }))
                .await
                .unwrap()["id"],
            post_id
        );
        assert_eq!(
            dispatch_mcp_call(
                &state,
                "message_board__unsubscribe_post",
                json!({ "role": "qa", "post_id": post_id })
            )
            .await
            .unwrap()["subscribed"],
            false
        );
        assert_eq!(
            dispatch_mcp_call(&state, "unknown", json!({})).await.unwrap_err(),
            "unknown message board tool: unknown"
        );
    }

    #[test]
    fn mcp_tool_catalog_publishes_all_board_tools() {
        let catalog = mcp_tool_catalog();
        let names = catalog.tools.iter().map(|tool| tool.name.as_str()).collect::<Vec<_>>();
        for expected in [
            "message_board__list_posts",
            "message_board__list_archived_posts",
            "message_board__archive_post",
            "message_board__unarchive_post",
            "message_board__read_post",
            "message_board__create_post",
            "message_board__create_comment",
            "message_board__toggle_comment_reaction",
            "message_board__subscribe_post",
            "message_board__unsubscribe_post",
            "message_board__list_subscriptions",
        ] {
            assert!(names.contains(&expected), "missing tool descriptor {expected}");
        }
        let create = catalog
            .tools
            .iter()
            .find(|tool| tool.name == "message_board__create_post")
            .unwrap();
        let required = create.input_schema["required"].as_array().unwrap();
        for field in ["author", "title", "body"] {
            assert!(required.iter().any(|required| required == field), "missing required {field}");
        }
    }

    #[tokio::test]
    async fn plugin_serves_health_state_and_spa_without_frame_csp() {
        let (roost, task) = mock_bridge(RoostMock::default()).await;
        let app = router(test_board(), roost);
        let health = request(&app, Method::GET, "/healthz", None).await;
        assert_eq!(health.status(), StatusCode::OK);
        let state = request(&app, Method::GET, "/api/state", None).await;
        assert_eq!(json_body(state).await["agents"], json!([]));
        let root = request(&app, Method::GET, "/?plugin=message-board", None).await;
        assert_eq!(root.status(), StatusCode::OK);
        assert!(root.headers().get("content-security-policy").is_none());
        task.abort();
    }
}
