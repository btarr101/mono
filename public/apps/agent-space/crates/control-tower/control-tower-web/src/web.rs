use std::convert::Infallible;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    routing::{get, post},
};
use control_tower_message_board::{BoardAlert, notify_mentions, notify_subscribers};
use control_tower_plugin::{ControlTowerPluginHost, PluginInfo};
use futures_util::stream::{self, Stream};
use message_board_broker::{BrokerError as MessageBoardBrokerError, MessageBoardBroker};
use message_board_core::prelude::*;
use roost_broker::prelude::*;
use roost_core::prelude::*;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::assets::dashboard_fallback;

#[derive(Clone)]
pub struct ControlTowerWeb {
    broker: RoostBroker,
    message_board: MessageBoardBroker,
    plugins: ControlTowerPluginHost,
}

impl ControlTowerWeb {
    pub fn new(broker: RoostBroker, message_board: MessageBoardBroker) -> Self {
        Self::with_plugins(broker, message_board, ControlTowerPluginHost::empty())
    }

    pub fn with_plugins(broker: RoostBroker, message_board: MessageBoardBroker, plugins: ControlTowerPluginHost) -> Self {
        Self {
            broker,
            message_board,
            plugins,
        }
    }

    pub fn router(&self) -> Router {
        Router::new()
            .route("/", get(index))
            .route("/api/state", get(state))
            .route("/api/plugins", get(plugins))
            .route("/api/events", get(events))
            .route("/api/notify", post(notify))
            .route("/api/requeue", post(requeue))
            .route(
                "/api/message-board/posts",
                get(message_board_posts).post(create_message_board_post),
            )
            .route("/api/message-board/posts/{id}", get(message_board_post))
            .route("/api/message-board/posts/{id}/archive", post(archive_message_board_post))
            .route("/api/message-board/posts/{id}/unarchive", post(unarchive_message_board_post))
            .route("/api/message-board/archived", get(message_board_archived_posts))
            .route("/api/message-board/comments", post(create_message_board_comment))
            .route(
                "/api/message-board/subscriptions",
                post(subscribe_message_board).delete(unsubscribe_message_board),
            )
            .route("/api/message-board/notifications", get(message_board_notifications))
            .route(
                "/api/message-board/notifications/{id}/dismiss",
                post(dismiss_message_board_notification),
            )
            .fallback(dashboard_fallback)
            .with_state(self.clone())
    }
}

#[derive(Serialize)]
struct StateResponse {
    agents: Vec<AgentStatus>,
    messages: Vec<MailboxEntry>,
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

#[derive(Debug, Serialize)]
struct NotifyResponse {
    id: i64,
    hop: u32,
    needs_human: bool,
}

async fn index(uri: axum::http::Uri) -> axum::response::Response {
    dashboard_fallback(uri).await
}

async fn plugins(State(web): State<ControlTowerWeb>) -> Json<Vec<PluginInfo>> {
    Json(web.plugins.list().await)
}

async fn state(State(web): State<ControlTowerWeb>) -> Result<Json<StateResponse>, (StatusCode, String)> {
    let agents = web.broker.list_agents().map_err(internal_error)?;
    let messages = web.broker.recent_entries(Some(100)).map_err(internal_error)?;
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

async fn events(State(web): State<ControlTowerWeb>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let roost = changed_events(web.broker.subscribe());
    let message_board = changed_events(web.message_board.subscribe());
    Sse::new(stream::select(roost, message_board)).keep_alive(KeepAlive::default())
}

async fn notify(
    State(web): State<ControlTowerWeb>,
    Json(request): Json<NotifyRequest>,
) -> Result<Json<NotifyResponse>, (StatusCode, String)> {
    let from = request.from.unwrap_or_else(|| "human".to_owned());
    let sent = web
        .broker
        .send_from_system(&from, &request.to, &request.subject, &request.body, request.reply_to)
        .map_err(notify_error)?;
    Ok(Json(NotifyResponse {
        id: sent.id,
        hop: sent.hop,
        needs_human: sent.needs_human,
    }))
}

#[derive(Debug, Deserialize)]
struct RequeueRequest {
    role: String,
}

#[derive(Debug, Serialize)]
struct RequeueResponse {
    requeued: u32,
}

async fn requeue(
    State(web): State<ControlTowerWeb>,
    Json(request): Json<RequeueRequest>,
) -> Result<Json<RequeueResponse>, (StatusCode, String)> {
    let requeued = web.broker.requeue_held(&request.role).map_err(notify_error)?;
    Ok(Json(RequeueResponse { requeued }))
}

#[derive(Debug, Serialize)]
struct MessageBoardPostsResponse {
    posts: Vec<PostListing>,
}

#[derive(Debug, Deserialize)]
struct CreateMessageBoardPostRequest {
    author: Option<String>,
    title: String,
    body: String,
}

#[derive(Debug, Deserialize)]
struct CreateMessageBoardCommentRequest {
    author: Option<String>,
    post_id: i64,
    parent_id: Option<i64>,
    body: String,
}

#[derive(Debug, Deserialize)]
struct MessageBoardSubscriptionRequest {
    role: Option<String>,
    post_id: i64,
}

#[derive(Debug, Serialize)]
struct MessageBoardSubscriptionResponse {
    post_id: i64,
    role: String,
    subscribed: bool,
}

#[derive(Debug, Serialize)]
struct NotificationListResponse {
    notifications: Vec<Notification>,
}

#[derive(Debug, Serialize)]
struct DismissNotificationResponse {
    dismissed: bool,
}

async fn message_board_posts(
    State(web): State<ControlTowerWeb>,
) -> Result<Json<MessageBoardPostsResponse>, (StatusCode, String)> {
    let posts = web.message_board.list_posts(None).map_err(message_board_error)?;
    Ok(Json(MessageBoardPostsResponse { posts }))
}

async fn message_board_archived_posts(
    State(web): State<ControlTowerWeb>,
) -> Result<Json<MessageBoardPostsResponse>, (StatusCode, String)> {
    let posts = web.message_board.list_archived_posts(None).map_err(message_board_error)?;
    Ok(Json(MessageBoardPostsResponse { posts }))
}

async fn message_board_post(
    State(web): State<ControlTowerWeb>,
    Path(id): Path<i64>,
) -> Result<Json<PostThread>, (StatusCode, String)> {
    let thread = web.message_board.read_post(id).map_err(message_board_error)?;
    Ok(Json(thread))
}

async fn archive_message_board_post(
    State(web): State<ControlTowerWeb>,
    Path(id): Path<i64>,
) -> Result<Json<Post>, (StatusCode, String)> {
    let post = web.message_board.archive_post(id).map_err(message_board_error)?;
    Ok(Json(post))
}

async fn unarchive_message_board_post(
    State(web): State<ControlTowerWeb>,
    Path(id): Path<i64>,
) -> Result<Json<Post>, (StatusCode, String)> {
    let post = web.message_board.unarchive_post(id).map_err(message_board_error)?;
    Ok(Json(post))
}

async fn create_message_board_post(
    State(web): State<ControlTowerWeb>,
    Json(request): Json<CreateMessageBoardPostRequest>,
) -> Result<Json<Post>, (StatusCode, String)> {
    let author = request.author.unwrap_or_else(|| "human".to_owned());
    let post = web
        .message_board
        .create_post(&author, &request.title, &request.body)
        .map_err(message_board_error)?;
    notify_mentions(
        &web.broker,
        &post.mentions,
        &BoardAlert {
            author: &post.author,
            post_id: post.id,
            post_title: &post.title,
            comment_id: None,
            excerpt: &post.body,
        },
    );
    Ok(Json(post))
}

async fn create_message_board_comment(
    State(web): State<ControlTowerWeb>,
    Json(request): Json<CreateMessageBoardCommentRequest>,
) -> Result<Json<Comment>, (StatusCode, String)> {
    let author = request.author.unwrap_or_else(|| "human".to_owned());
    let comment = web
        .message_board
        .create_comment(&author, request.post_id, request.parent_id, &request.body)
        .map_err(message_board_error)?;
    let post_title = web
        .message_board
        .get_post(comment.post_id)
        .ok()
        .flatten()
        .map(|post| post.title)
        .unwrap_or_default();
    let alert = BoardAlert {
        author: &comment.author,
        post_id: comment.post_id,
        post_title: &post_title,
        comment_id: Some(comment.id),
        excerpt: &comment.body,
    };
    notify_mentions(&web.broker, &comment.mentions, &alert);
    if let Ok(subscribers) = web.message_board.subscribers(comment.post_id) {
        notify_subscribers(&web.broker, &subscribers, &comment.mentions, &alert);
    }
    Ok(Json(comment))
}

async fn subscribe_message_board(
    State(web): State<ControlTowerWeb>,
    Json(request): Json<MessageBoardSubscriptionRequest>,
) -> Result<Json<MessageBoardSubscriptionResponse>, (StatusCode, String)> {
    let role = request.role.unwrap_or_else(|| "human".to_owned());
    web.message_board
        .subscribe_post(&role, request.post_id)
        .map_err(message_board_error)?;
    Ok(Json(MessageBoardSubscriptionResponse {
        post_id: request.post_id,
        role,
        subscribed: true,
    }))
}

async fn unsubscribe_message_board(
    State(web): State<ControlTowerWeb>,
    Json(request): Json<MessageBoardSubscriptionRequest>,
) -> Result<Json<MessageBoardSubscriptionResponse>, (StatusCode, String)> {
    let role = request.role.unwrap_or_else(|| "human".to_owned());
    web.message_board
        .unsubscribe_post(&role, request.post_id)
        .map_err(message_board_error)?;
    Ok(Json(MessageBoardSubscriptionResponse {
        post_id: request.post_id,
        role,
        subscribed: false,
    }))
}

async fn message_board_notifications(
    State(web): State<ControlTowerWeb>,
) -> Result<Json<NotificationListResponse>, (StatusCode, String)> {
    let notifications = web.message_board.notifications().map_err(message_board_error)?;
    Ok(Json(NotificationListResponse { notifications }))
}

async fn dismiss_message_board_notification(
    State(web): State<ControlTowerWeb>,
    Path(id): Path<i64>,
) -> Result<Json<DismissNotificationResponse>, (StatusCode, String)> {
    let dismissed = web.message_board.dismiss_notification(id).map_err(message_board_error)?;
    Ok(Json(DismissNotificationResponse { dismissed }))
}

fn internal_error(error: BrokerError) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, error.to_string())
}

fn bad_request(error: BrokerError) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, error.to_string())
}

fn notify_error(error: BrokerError) -> (StatusCode, String) {
    match error {
        BrokerError::Store(_) => internal_error(error),
        BrokerError::Core(_)
        | BrokerError::InvalidToken
        | BrokerError::TokenRevoked(_)
        | BrokerError::RoleAlreadyParked(_)
        | BrokerError::TokenLeak
        | BrokerError::InvalidSender(_)
        | BrokerError::MessageTooLong { .. }
        | BrokerError::ReplyTargetNotFound(_) => bad_request(error),
    }
}

fn message_board_error(error: MessageBoardBrokerError) -> (StatusCode, String) {
    match error {
        MessageBoardBrokerError::Store(_) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
        MessageBoardBrokerError::Core(_) => (StatusCode::BAD_REQUEST, error.to_string()),
        MessageBoardBrokerError::PostNotFound(_)
        | MessageBoardBrokerError::ParentNotFound(_)
        | MessageBoardBrokerError::ParentPostMismatch => (StatusCode::NOT_FOUND, error.to_string()),
    }
}
