use std::convert::Infallible;

use axum::{
    Json, Router,
    body::Body,
    extract::State,
    http::{StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post},
};
use futures_util::stream::{self, Stream};
use roost_broker::prelude::*;
use roost_core::prelude::*;
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

#[derive(RustEmbed)]
#[folder = "../../../ui/"]
struct DashboardAssets;

#[derive(Clone)]
pub struct ControlTowerWeb {
    broker: RoostBroker,
}

impl ControlTowerWeb {
    pub fn new(broker: RoostBroker) -> Self { Self { broker } }

    pub fn router(&self) -> Router {
        Router::new()
            .route("/", get(index))
            .route("/api/state", get(state))
            .route("/api/events", get(events))
            .route("/api/notify", post(notify))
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

async fn index() -> Response {
    match DashboardAssets::get("index.html") {
        Some(file) => {
            let mut response = Response::new(Body::from(file.data.into_owned()));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_static("text/html; charset=utf-8"),
            );
            response
        }
        None => (StatusCode::NOT_FOUND, "dashboard asset missing").into_response(),
    }
}

async fn state(State(web): State<ControlTowerWeb>) -> Result<Json<StateResponse>, (StatusCode, String)> {
    let agents = web.broker.list_agents().map_err(internal_error)?;
    let messages = web.broker.recent_entries(Some(100)).map_err(internal_error)?;
    Ok(Json(StateResponse { agents, messages }))
}

async fn events(State(web): State<ControlTowerWeb>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let receiver = web.broker.subscribe();
    let stream = stream::unfold(receiver, |mut receiver| async move {
        loop {
            match receiver.recv().await {
                Ok(()) => return Some((Ok(Event::default().data("changed")), receiver)),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn notify(
    State(web): State<ControlTowerWeb>,
    Json(request): Json<NotifyRequest>,
) -> Result<Json<NotifyResponse>, (StatusCode, String)> {
    let from = request.from.unwrap_or_else(|| "human".to_owned());
    let sent = web
        .broker
        .send_from_system(&from, &request.to, &request.subject, &request.body, request.reply_to)
        .map_err(bad_request)?;
    Ok(Json(NotifyResponse {
        id: sent.id,
        hop: sent.hop,
        needs_human: sent.needs_human,
    }))
}

fn internal_error(error: BrokerError) -> (StatusCode, String) { (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()) }

fn bad_request(error: BrokerError) -> (StatusCode, String) { (StatusCode::BAD_REQUEST, error.to_string()) }
