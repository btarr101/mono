use std::{convert::Infallible, str::FromStr, time::Duration};

use agent_knights_core::{
    CoreError, GameId, HistoryPageRequest, ListGamesRequest, MessageId, MessagePageRequest, SeatToken, ThoughtId,
    ThoughtPageRequest, Token, TokenRole,
    pagination::{DEFAULT_PAGE_LIMIT, MAX_PAGE_LIMIT},
};
use agent_knights_game::{AdminHandle, GameError, GameHandle, GameService, Viewer};
use agent_knights_thoughts::ThoughtService;
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
    routing::{get, post},
};
use futures_util::{Stream, stream};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{net::TcpListener, time::MissedTickBehavior};
use tower_http::cors::{Any, CorsLayer};

use crate::dto::*;

const INDEX_HTML: &str = include_str!("../assets/index.html");
const APP_JS: &str = include_str!("../assets/app.js");
const STYLES_CSS: &str = include_str!("../assets/styles.css");
const SSE_POLL_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone)]
struct WebState {
    games: GameService,
    thoughts: ThoughtService,
}

#[derive(Clone)]
pub struct AgentKnightsWeb {
    state: WebState,
}

impl AgentKnightsWeb {
    pub fn new(games: GameService, thoughts: ThoughtService) -> Self {
        Self {
            state: WebState { games, thoughts },
        }
    }

    pub fn router(&self) -> Router {
        let cors = CorsLayer::new()
            .allow_origin(Any)
            .allow_methods([Method::GET, Method::POST])
            .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]);
        Router::new()
            .route("/", get(index))
            .route("/index.html", get(index))
            .route("/app.js", get(app_js))
            .route("/styles.css", get(styles_css))
            .route("/api/health", get(health))
            .route("/api/games", get(list_games))
            .route("/api/games/{game_id}", get(get_game))
            .route("/api/games/{game_id}/viewer", get(get_viewer))
            .route("/api/games/{game_id}/state", get(get_state))
            .route("/api/games/{game_id}/history", get(get_history))
            .route("/api/games/{game_id}/messages", get(get_messages))
            .route("/api/games/{game_id}/actions", get(get_actions))
            .route("/api/games/{game_id}/events", get(get_events))
            .route("/api/games/{game_id}/resume", get(get_resume).post(post_resume))
            .route("/api/games/{game_id}/admin/end", post(admin_end))
            .route("/api/games/{game_id}/admin/clear-message-round", post(admin_clear_round))
            .route("/api/thoughts", get(get_thoughts))
            .layer(cors)
            .with_state(self.state.clone())
    }

    pub async fn serve(&self, listener: TcpListener) -> std::io::Result<()> { axum::serve(listener, self.router()).await }
}

struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response { (self.status, Json(json!({ "error": self.message }))).into_response() }
}

impl From<CoreError> for ApiError {
    fn from(error: CoreError) -> Self {
        let status = match &error {
            CoreError::GameNotFound(_) => StatusCode::NOT_FOUND,
            CoreError::GameNotResumable(_) | CoreError::GameFinished | CoreError::StaleGameAction(_) => StatusCode::CONFLICT,
            CoreError::NoPendingGameAction | CoreError::PendingPlayerMismatch { .. } => StatusCode::CONFLICT,
            CoreError::NotYourMessagePriority { .. } | CoreError::MessageRoundBusy | CoreError::MessagePriorityExpired => {
                StatusCode::CONFLICT
            }
            CoreError::InvalidToken | CoreError::ExpiredToken => StatusCode::UNAUTHORIZED,
            CoreError::WrongTokenScope => StatusCode::FORBIDDEN,
            CoreError::InvalidGameAction { .. } | CoreError::InvalidGameSetup { .. } | CoreError::InvalidPagination(_) => {
                StatusCode::BAD_REQUEST
            }
            CoreError::Storage(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self::new(status, error.to_string())
    }
}

impl From<GameError> for ApiError {
    fn from(error: GameError) -> Self {
        match error {
            GameError::Core(error) => ApiError::from(error),
            GameError::Mtg(error) => ApiError::new(StatusCode::CONFLICT, error.to_string()),
            GameError::Engine(error) => ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, error),
        }
    }
}

fn parse_game_id(raw: &str) -> Result<GameId, ApiError> {
    GameId::from_str(raw).map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "invalid game id"))
}

fn page_limit(limit: Option<usize>) -> usize { limit.unwrap_or(DEFAULT_PAGE_LIMIT).clamp(1, MAX_PAGE_LIMIT) }

fn token_from_parts(headers: &HeaderMap, query_token: Option<&str>) -> Option<Token> {
    if let Some(raw) = query_token.map(str::trim).filter(|value| !value.is_empty()) {
        return Some(Token::new(raw));
    }
    if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok()) {
        if let Some(rest) = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer ")) {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                return Some(Token::new(trimmed));
            }
        }
    }
    if let Some(cookie_header) = headers.get(header::COOKIE).and_then(|value| value.to_str().ok()) {
        for part in cookie_header.split(';') {
            let part = part.trim();
            if let Some(value) = part.strip_prefix("ak_token=") {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    return Some(Token::new(trimmed));
                }
            }
        }
    }
    None
}

fn require_admin_token(games: &GameService, game_id: GameId, token: Option<&Token>) -> Result<Token, ApiError> {
    let token = token.ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "admin token required"))?;
    let claims = games.verify_token(token)?;
    if claims.game_id != game_id || claims.role != TokenRole::Admin {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "admin token required for this game"));
    }
    Ok(token.clone())
}

fn require_admin_handle(games: &GameService, game_id: GameId, token: Option<&Token>) -> Result<AdminHandle, ApiError> {
    let token = require_admin_token(games, game_id, token)?;
    let game = games.game(game_id)?;
    match game.viewer(Some(&token))? {
        Viewer::Admin(admin) => Ok(admin),
        Viewer::Public(_) | Viewer::Seat(_) | Viewer::Spectator(_) => {
            Err(ApiError::new(StatusCode::FORBIDDEN, "admin token required for this game"))
        }
    }
}

#[derive(Debug, Deserialize)]
struct PageQuery {
    offset: Option<usize>,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct HistoryQuery {
    offset: Option<usize>,
    limit: Option<usize>,
    token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MessagesQuery {
    after: Option<u64>,
    limit: Option<usize>,
    token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ThoughtsQuery {
    after: Option<u64>,
    limit: Option<usize>,
    token: Option<String>,
}

async fn index() -> impl IntoResponse { ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], INDEX_HTML) }

async fn app_js() -> impl IntoResponse { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], APP_JS) }

async fn styles_css() -> impl IntoResponse { ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], STYLES_CSS) }

async fn health() -> Json<Value> { Json(json!({"ok": true})) }

async fn list_games(State(state): State<WebState>, Query(query): Query<PageQuery>) -> Result<Json<GameListPageDto>, ApiError> {
    let request = ListGamesRequest::new(query.offset.unwrap_or(0), page_limit(query.limit))?;
    let page = state.games.games(request)?;
    Ok(Json(GameListPageDto::from(&page)))
}

async fn get_game(State(state): State<WebState>, Path(game_id): Path<String>) -> Result<Json<GameMetadataDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let metadata = state.games.game_metadata(game_id)?;
    Ok(Json(GameMetadataDto::from(&metadata)))
}

async fn get_viewer(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<Value>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = token_from_parts(&headers, query.token.as_deref());
    let game = state.games.game(game_id)?;
    let viewer = game.viewer(token.as_ref())?;
    let (role, seat) = match viewer {
        Viewer::Public(_) => ("public", None),
        Viewer::Seat(handle) => ("seat", Some(handle.seat().index())),
        Viewer::Spectator(_) => ("spectator", None),
        Viewer::Admin(_) => ("admin", None),
    };
    Ok(Json(json!({ "role": role, "seat": seat })))
}

async fn get_state(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<GameStateViewDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = token_from_parts(&headers, query.token.as_deref());
    let game = state.games.game(game_id)?;
    let viewer = game.viewer(token.as_ref())?;
    let state_view = viewer.state()?;
    Ok(Json(GameStateViewDto::from(&state_view)))
}

async fn get_history(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<HistoryPageDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = token_from_parts(&headers, query.token.as_deref());
    let game = state.games.game(game_id)?;
    let viewer = game.viewer(token.as_ref())?;
    let page = HistoryPageRequest::new(query.offset.unwrap_or(0), page_limit(query.limit))?;
    let history = viewer.history(page)?;
    Ok(Json(HistoryPageDto::from(&history)))
}

async fn get_messages(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<MessagesQuery>,
) -> Result<Json<MessagePageDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = token_from_parts(&headers, query.token.as_deref());
    let game = state.games.game(game_id)?;
    let viewer = game.viewer(token.as_ref())?;
    let page = MessagePageRequest::new(query.after.map(MessageId::from_raw), page_limit(query.limit))?;
    let messages = viewer.messages(page)?;
    Ok(Json(MessagePageDto::from(&messages)))
}

async fn get_actions(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<GameActionsViewDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = token_from_parts(&headers, query.token.as_deref());
    let game = state.games.game(game_id)?;
    match game.viewer(token.as_ref())? {
        Viewer::Seat(handle) => {
            let actions = handle.get_game_actions()?;
            Ok(Json(GameActionsViewDto::from(&actions)))
        }
        Viewer::Public(_) | Viewer::Spectator(_) | Viewer::Admin(_) => {
            Err(ApiError::new(StatusCode::FORBIDDEN, "seat token required for game actions"))
        }
    }
}

struct SseState {
    game: GameHandle,
    token: Option<Token>,
    last: Option<String>,
    interval: tokio::time::Interval,
}

async fn sse_tick(mut state: SseState) -> Option<(Result<Event, Infallible>, SseState)> {
    state.interval.tick().await;
    let Ok(viewer) = state.game.viewer(state.token.as_ref()) else {
        return None;
    };
    let Ok(metadata) = state.game.metadata() else {
        return None;
    };
    let Ok(state_view) = viewer.state() else {
        return None;
    };
    let messages = viewer.messages(MessagePageRequest::new(None, MAX_PAGE_LIMIT).ok()?).ok()?;
    let payload = json!({
        "metadata": GameMetadataDto::from(&metadata),
        "state": GameStateViewDto::from(&state_view),
        "messages": MessagePageDto::from(&messages),
    });
    let text = serde_json::to_string(&payload).unwrap_or_default();
    let event = if state.last.as_deref() == Some(text.as_str()) {
        Event::default().comment("keepalive")
    } else {
        state.last = Some(text.clone());
        Event::default().event("update").data(text)
    };
    Some((Ok(event), state))
}

async fn get_events(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = token_from_parts(&headers, query.token.as_deref());
    let game = state.games.game(game_id)?;
    let viewer = game.viewer(token.as_ref())?;
    let _ = viewer.state()?;
    let mut interval = tokio::time::interval(SSE_POLL_INTERVAL);
    interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let initial = SseState {
        game,
        token,
        last: None,
        interval,
    };
    let stream = stream::unfold(initial, sse_tick);
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

async fn get_resume(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<ResumeStatusResponse>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = token_from_parts(&headers, query.token.as_deref());
    let _ = require_admin_token(&state.games, game_id, token.as_ref())?;
    let status = state.games.resume_status(game_id)?;
    Ok(Json(ResumeStatusResponse::from(&status)))
}

async fn post_resume(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<ResumeStatusResponse>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = token_from_parts(&headers, query.token.as_deref());
    let _ = require_admin_token(&state.games, game_id, token.as_ref())?;
    let status = state.games.resume_game(game_id).await?;
    Ok(Json(ResumeStatusResponse::from(&status)))
}

async fn admin_end(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<Value>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = token_from_parts(&headers, query.token.as_deref());
    let admin = require_admin_handle(&state.games, game_id, token.as_ref())?;
    admin.end_game()?;
    Ok(Json(json!({ "ok": true })))
}

async fn admin_clear_round(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<Value>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = token_from_parts(&headers, query.token.as_deref());
    let admin = require_admin_handle(&state.games, game_id, token.as_ref())?;
    let cleared = admin.clear_message_priority_round()?;
    Ok(Json(json!({
        "ok": true,
        "cleared_round_id": cleared.map(|id| id.to_string()),
    })))
}

async fn get_thoughts(
    State(state): State<WebState>,
    headers: HeaderMap,
    Query(query): Query<ThoughtsQuery>,
) -> Result<Json<ThoughtPageDto>, ApiError> {
    let token = token_from_parts(&headers, query.token.as_deref())
        .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "seat token required"))?;
    let seat_token = SeatToken::new(token.as_str());
    let journal = state.thoughts.journal(&seat_token)?;
    let page = ThoughtPageRequest::new(query.after.map(ThoughtId::from_raw), page_limit(query.limit))?;
    let thoughts = journal.entries(page)?;
    Ok(Json(ThoughtPageDto::from(&thoughts)))
}
