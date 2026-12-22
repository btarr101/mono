use std::convert::Infallible;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    routing::{get, post},
};
use board_broker::{BoardBroker, BrokerError as BoardBrokerError};
use board_core::prelude::*;
use futures_util::stream::{self, Stream};
use roost_broker::prelude::*;
use roost_core::prelude::*;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::assets::dashboard_fallback;

#[derive(Clone)]
pub struct ControlTowerWeb {
    broker: RoostBroker,
    board: BoardBroker,
}

impl ControlTowerWeb {
    pub fn new(broker: RoostBroker, board: BoardBroker) -> Self { Self { broker, board } }

    pub fn router(&self) -> Router {
        Router::new()
            .route("/", get(index))
            .route("/api/state", get(state))
            .route("/api/events", get(events))
            .route("/api/notify", post(notify))
            .route("/api/requeue", post(requeue))
            .route("/api/board/posts", get(board_posts).post(create_board_post))
            .route("/api/board/posts/{id}", get(board_post))
            .route("/api/board/comments", post(create_board_comment))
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

async fn index(uri: axum::http::Uri) -> axum::response::Response { dashboard_fallback(uri).await }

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
    let board = changed_events(web.board.subscribe());
    Sse::new(stream::select(roost, board)).keep_alive(KeepAlive::default())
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
struct BoardPostsResponse {
    posts: Vec<PostListing>,
}

#[derive(Debug, Deserialize)]
struct CreateBoardPostRequest {
    author: Option<String>,
    title: String,
    body: String,
}

#[derive(Debug, Deserialize)]
struct CreateBoardCommentRequest {
    author: Option<String>,
    post_id: i64,
    parent_id: Option<i64>,
    body: String,
}

async fn board_posts(State(web): State<ControlTowerWeb>) -> Result<Json<BoardPostsResponse>, (StatusCode, String)> {
    let posts = web.board.list_posts(None).map_err(board_error)?;
    Ok(Json(BoardPostsResponse { posts }))
}

async fn board_post(State(web): State<ControlTowerWeb>, Path(id): Path<i64>) -> Result<Json<PostThread>, (StatusCode, String)> {
    let thread = web.board.read_post(id).map_err(board_error)?;
    Ok(Json(thread))
}

async fn create_board_post(
    State(web): State<ControlTowerWeb>,
    Json(request): Json<CreateBoardPostRequest>,
) -> Result<Json<Post>, (StatusCode, String)> {
    let author = request.author.unwrap_or_else(|| "human".to_owned());
    let post = web
        .board
        .create_post(&author, &request.title, &request.body)
        .map_err(board_error)?;
    Ok(Json(post))
}

async fn create_board_comment(
    State(web): State<ControlTowerWeb>,
    Json(request): Json<CreateBoardCommentRequest>,
) -> Result<Json<Comment>, (StatusCode, String)> {
    let author = request.author.unwrap_or_else(|| "human".to_owned());
    let comment = web
        .board
        .create_comment(&author, request.post_id, request.parent_id, &request.body)
        .map_err(board_error)?;
    Ok(Json(comment))
}

fn internal_error(error: BrokerError) -> (StatusCode, String) { (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()) }

fn bad_request(error: BrokerError) -> (StatusCode, String) { (StatusCode::BAD_REQUEST, error.to_string()) }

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

fn board_error(error: BoardBrokerError) -> (StatusCode, String) {
    match error {
        BoardBrokerError::Store(_) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
        BoardBrokerError::Core(_) => (StatusCode::BAD_REQUEST, error.to_string()),
        BoardBrokerError::PostNotFound(_) | BoardBrokerError::ParentNotFound(_) | BoardBrokerError::ParentPostMismatch => {
            (StatusCode::NOT_FOUND, error.to_string())
        }
    }
}
