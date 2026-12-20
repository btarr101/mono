use std::{convert::Infallible, str::FromStr, time::Duration};

use agent_knights_core::{
    CoreError, GameId, GameSetup, GameStateView, HistoryPageRequest, ListGamesRequest, MessageId, MessagePageRequest, SeatToken,
    TableTalkMode, ThoughtId, ThoughtPageRequest, Token, TokenRole,
    pagination::{DEFAULT_PAGE_LIMIT, MAX_PAGE_LIMIT},
};
use agent_knights_game::{AdminHandle, GameError, GameHandle, GameService, Viewer};
use agent_knights_thoughts::ThoughtService;
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderName, Method, StatusCode, header},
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

use crate::{
    auth::{AdminAuth, clear_session_cookie_header, session_cookie_header, session_id_from_cookie_header},
    cards::{CardDetailsDto, CardIndex},
    dto::*,
};

const SSE_POLL_INTERVAL: Duration = Duration::from_millis(500);
const ADMIN_CSRF_HEADER: &str = "x-ak-admin";
const WATCH_COOKIE_MAX_AGE_SECONDS: i64 = 86_400;

#[derive(Clone)]
struct WebState {
    games: GameService,
    thoughts: ThoughtService,
    auth: AdminAuth,
    cards: CardIndex,
}

#[derive(Clone)]
pub struct AgentKnightsWeb {
    state: WebState,
}

impl AgentKnightsWeb {
    pub fn new(games: GameService, thoughts: ThoughtService) -> Self {
        Self::with_admin_auth(games, thoughts, AdminAuth::from_env())
    }

    pub fn with_admin_auth(games: GameService, thoughts: ThoughtService, auth: AdminAuth) -> Self {
        let cards = CardIndex::new(games.catalog().cards_json_path().to_path_buf());
        Self {
            state: WebState {
                games,
                thoughts,
                auth,
                cards,
            },
        }
    }

    pub fn router(&self) -> Router {
        let cors = CorsLayer::new()
            .allow_origin(Any)
            .allow_methods([Method::GET, Method::POST])
            .allow_headers([
                header::AUTHORIZATION,
                header::CONTENT_TYPE,
                HeaderName::from_static(ADMIN_CSRF_HEADER),
            ]);
        Router::new()
            .route("/api/health", get(health))
            .route("/api/auth/login", post(auth_login))
            .route("/api/auth/logout", post(auth_logout))
            .route("/api/auth/me", get(auth_me))
            .route("/api/games", get(list_games).post(create_game))
            .route("/api/games/{game_id}", get(get_game))
            .route("/api/games/{game_id}/creation", get(get_create_status))
            .route("/api/games/{game_id}/watch", post(watch_game))
            .route("/api/games/{game_id}/viewer", get(get_viewer))
            .route("/api/games/{game_id}/state", get(get_state))
            .route("/api/games/{game_id}/history", get(get_history))
            .route("/api/games/{game_id}/messages", get(get_messages))
            .route("/api/games/{game_id}/actions", get(get_actions))
            .route("/api/games/{game_id}/events", get(get_events))
            .route("/api/games/{game_id}/resume", get(get_resume).post(post_resume))
            .route("/api/games/{game_id}/admin/end", post(admin_end))
            .route("/api/games/{game_id}/admin/clear-message-round", post(admin_clear_round))
            .route("/api/games/{game_id}/admin/handoff", get(admin_handoff))
            .route("/api/games/{game_id}/admin/export", get(admin_export))
            .route("/api/cards/{name}", get(get_card))
            .route("/api/thoughts", get(get_thoughts))
            .fallback(crate::assets::client_assets_handler)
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
            CoreError::GameNotResumable(_)
            | CoreError::GameNotReplayable { .. }
            | CoreError::GameFinished
            | CoreError::StaleGameAction(_) => StatusCode::CONFLICT,
            CoreError::NoPendingGameAction | CoreError::PendingPlayerMismatch { .. } => StatusCode::CONFLICT,
            CoreError::NotYourMessagePriority { .. } | CoreError::MessageRoundBusy | CoreError::MessagePriorityExpired => {
                StatusCode::CONFLICT
            }
            CoreError::InvalidToken | CoreError::ExpiredToken => StatusCode::UNAUTHORIZED,
            CoreError::WrongTokenScope => StatusCode::FORBIDDEN,
            CoreError::InvalidGameAction { .. }
            | CoreError::ActionRejected(_)
            | CoreError::InvalidGameSetup { .. }
            | CoreError::InvalidPagination(_) => StatusCode::BAD_REQUEST,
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

fn query_or_bearer_token(headers: &HeaderMap, query_token: Option<&str>) -> Option<Token> {
    if let Some(raw) = query_token.map(str::trim).filter(|value| !value.is_empty()) {
        return Some(Token::new(raw));
    }
    let auth = headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok())?;
    let rest = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer "))?;
    let trimmed = rest.trim();
    (!trimmed.is_empty()).then(|| Token::new(trimmed))
}

fn cookie_token(headers: &HeaderMap) -> Option<Token> {
    let cookie_header = headers.get(header::COOKIE).and_then(|value| value.to_str().ok())?;
    for part in cookie_header.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix("ak_token=") {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(Token::new(trimmed));
            }
        }
    }
    None
}

fn admin_session_id(headers: &HeaderMap) -> Option<String> {
    let cookie_header = headers.get(header::COOKIE).and_then(|value| value.to_str().ok())?;
    session_id_from_cookie_header(cookie_header)
}

fn admin_session_valid(state: &WebState, headers: &HeaderMap) -> bool {
    admin_session_id(headers).is_some_and(|session_id| state.auth.session_is_valid(&session_id))
}

fn require_admin_header(headers: &HeaderMap) -> Result<(), ApiError> {
    let present = headers
        .get(ADMIN_CSRF_HEADER)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.trim() == "1");
    if present {
        Ok(())
    } else {
        Err(ApiError::new(StatusCode::FORBIDDEN, "missing X-AK-Admin header"))
    }
}

fn require_admin_session(state: &WebState, headers: &HeaderMap) -> Result<(), ApiError> {
    if !admin_session_valid(state, headers) {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "admin session required"));
    }
    require_admin_header(headers)
}

async fn resolve_viewer_token(
    state: &WebState,
    game_id: GameId,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> Result<Option<Token>, ApiError> {
    if let Some(token) = query_or_bearer_token(headers, query_token) {
        return Ok(Some(token));
    }
    if admin_session_valid(state, headers) {
        let tokens = state.games.game_tokens(game_id).await?;
        return Ok(Some(Token::new(tokens.admin_token.as_str())));
    }
    if let Some(token) = cookie_token(headers) {
        return Ok(Some(token));
    }
    Ok(None)
}

fn verify_admin_token(state: &WebState, game_id: GameId, token: &Token) -> Result<(), ApiError> {
    let claims = state.games.verify_token(token)?;
    if claims.game_id != game_id || claims.role != TokenRole::Admin {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "admin token required for this game"));
    }
    Ok(())
}

async fn require_admin_token(
    state: &WebState,
    game_id: GameId,
    headers: &HeaderMap,
    query_token: Option<&str>,
    require_csrf: bool,
) -> Result<Token, ApiError> {
    if let Some(token) = query_or_bearer_token(headers, query_token) {
        verify_admin_token(state, game_id, &token)?;
        return Ok(token);
    }
    if admin_session_valid(state, headers) {
        if require_csrf {
            require_admin_header(headers)?;
        }
        let tokens = state.games.game_tokens(game_id).await?;
        return Ok(Token::new(tokens.admin_token.as_str()));
    }
    if let Some(token) = cookie_token(headers) {
        verify_admin_token(state, game_id, &token)?;
        return Ok(token);
    }
    Err(ApiError::new(StatusCode::UNAUTHORIZED, "admin token required"))
}

async fn require_admin_handle(
    state: &WebState,
    game_id: GameId,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> Result<AdminHandle, ApiError> {
    let token = require_admin_token(state, game_id, headers, query_token, true).await?;
    let game = state.games.game(game_id)?;
    match game.viewer(Some(&token))? {
        Viewer::Admin(admin) => Ok(admin),
        Viewer::Public(_) | Viewer::Seat(_) | Viewer::Spectator(_) => {
            Err(ApiError::new(StatusCode::FORBIDDEN, "admin token required for this game"))
        }
    }
}

fn login_rate_key(headers: &HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "local".to_owned())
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

#[derive(Debug, Deserialize)]
struct LoginRequest {
    username: String,
    password: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TableTalkModeRequest {
    Off,
    TurnStart,
    RoundBoundary,
    SignificantEvent,
}

impl From<TableTalkModeRequest> for TableTalkMode {
    fn from(mode: TableTalkModeRequest) -> Self {
        match mode {
            TableTalkModeRequest::Off => TableTalkMode::Off,
            TableTalkModeRequest::TurnStart => TableTalkMode::TurnStart,
            TableTalkModeRequest::RoundBoundary => TableTalkMode::RoundBoundary,
            TableTalkModeRequest::SignificantEvent => TableTalkMode::SignificantEvent,
        }
    }
}

#[derive(Debug, Deserialize)]
struct CreateGameRequest {
    decks: Vec<String>,
    deck_names: Option<Vec<String>>,
    player_names: Option<Vec<String>>,
    base_seed: Option<u64>,
    max_turns: Option<u32>,
    message_timeout_ms: Option<u64>,
    action_timeout_ms: Option<u64>,
    greetings: Option<Vec<String>>,
    silent_seats: Option<Vec<usize>>,
    table_talk: Option<TableTalkModeRequest>,
}

async fn health() -> Json<Value> { Json(json!({"ok": true})) }

async fn auth_login(
    State(state): State<WebState>,
    headers: HeaderMap,
    Json(request): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    let key = login_rate_key(&headers);
    if !state.auth.allow_login_attempt(&key) {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "too many failed login attempts; try again later",
        ));
    }
    if !state.auth.is_configured() {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "admin login is not configured (set AK_ADMIN_USERNAME and AK_ADMIN_PASSWORD_HASH)",
        ));
    }
    let username = request.username.trim();
    if !state.auth.verify_credentials(username, &request.password) {
        state.auth.record_login_failure(&key);
        tokio::time::sleep(Duration::from_millis(250)).await;
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "invalid username or password"));
    }
    state.auth.clear_login_failures(&key);
    let session_id = state.auth.create_session();
    let body = AuthMeResponse {
        admin: true,
        username: Some(username.to_owned()),
    };
    Ok(([(header::SET_COOKIE, session_cookie_header(&session_id))], Json(body)).into_response())
}

async fn auth_logout(State(state): State<WebState>, headers: HeaderMap) -> Response {
    if let Some(session_id) = admin_session_id(&headers) {
        state.auth.destroy_session(&session_id);
    }
    (
        [(header::SET_COOKIE, clear_session_cookie_header())],
        Json(json!({ "ok": true })),
    )
        .into_response()
}

async fn auth_me(State(state): State<WebState>, headers: HeaderMap) -> Json<AuthMeResponse> {
    let admin = admin_session_valid(&state, &headers);
    let username = if admin {
        state.auth.username().map(str::to_owned)
    } else {
        None
    };
    Json(AuthMeResponse { admin, username })
}

fn live_seat_lives(games: &GameService, game_id: GameId) -> Option<Vec<SeatLifeDto>> {
    let game = games.game(game_id).ok()?;
    let viewer = game.viewer(None).ok()?;
    let state = viewer.state().ok()?;
    let public = match &state {
        GameStateView::Public(state) => state,
        GameStateView::Seat(state) => &state.public,
        GameStateView::Full(state) => &state.public,
    };
    Some(
        public
            .players
            .iter()
            .map(|player| SeatLifeDto {
                seat: player.seat.index(),
                life: player.life,
            })
            .collect(),
    )
}

async fn list_games(State(state): State<WebState>, Query(query): Query<PageQuery>) -> Result<Json<GameListPageDto>, ApiError> {
    let request = ListGamesRequest::new(query.offset.unwrap_or(0), page_limit(query.limit))?;
    let page = state.games.games(request).await?;
    let games = page
        .games
        .iter()
        .map(|metadata| {
            let loaded = state.games.game(metadata.game_id).is_ok();
            let live = loaded && !metadata.status.is_terminal();
            GameListEntryDto {
                metadata: GameMetadataDto::from(metadata),
                live,
                seat_lives: loaded.then(|| live_seat_lives(&state.games, metadata.game_id)).flatten(),
            }
        })
        .collect();
    Ok(Json(GameListPageDto {
        games,
        total: page.total,
        next_offset: page.next_offset,
    }))
}

async fn create_game(
    State(state): State<WebState>,
    headers: HeaderMap,
    Json(request): Json<CreateGameRequest>,
) -> Result<Json<CreateStatusResponse>, ApiError> {
    require_admin_session(&state, &headers)?;
    let message_timeout = match request.message_timeout_ms {
        Some(ms) => {
            Some(chrono::Duration::milliseconds(i64::try_from(ms).map_err(|_| {
                ApiError::new(StatusCode::BAD_REQUEST, "message_timeout_ms is too large")
            })?))
        }
        None => None,
    };
    let action_timeout = match request.action_timeout_ms {
        Some(ms) => {
            Some(chrono::Duration::milliseconds(i64::try_from(ms).map_err(|_| {
                ApiError::new(StatusCode::BAD_REQUEST, "action_timeout_ms is too large")
            })?))
        }
        None => None,
    };
    let setup = GameSetup {
        decks: request.decks,
        deck_names: request.deck_names,
        player_names: request.player_names,
        base_seed: request.base_seed,
        max_turns: request.max_turns,
        message_timeout,
        action_timeout,
        greetings: request.greetings,
        silent_seats: request.silent_seats,
        table_talk: request.table_talk.map(TableTalkMode::from),
        priority_prompt_policy: None,
        simulator_revision: None,
        deck_sources: None,
        simulator_revision_segments: None,
        lazy_priority_seats: None,
    };
    let status = state.games.start_create_game(setup).await?;
    Ok(Json(CreateStatusResponse::from(&status)))
}

async fn get_create_status(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<CreateStatusResponse>, ApiError> {
    if !admin_session_valid(&state, &headers) {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "admin session required"));
    }
    let game_id = parse_game_id(&game_id)?;
    let status = state.games.create_status(game_id).await?;
    Ok(Json(CreateStatusResponse::from(&status)))
}

async fn watch_game(State(state): State<WebState>, Path(game_id): Path<String>) -> Result<Response, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let _ = state.games.game_metadata(game_id).await?;
    let tokens = state.games.game_tokens(game_id).await?;
    let cookie = format!(
        "ak_token={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        tokens.spectator_token.as_str(),
        WATCH_COOKIE_MAX_AGE_SECONDS
    );
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({ "ok": true }))).into_response())
}

async fn get_card(State(state): State<WebState>, Path(name): Path<String>) -> Result<Json<CardDetailsDto>, ApiError> {
    let cards = state.cards.clone();
    let lookup_name = name.clone();
    let details = tokio::task::spawn_blocking(move || cards.lookup(&lookup_name))
        .await
        .map_err(|error| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("card lookup failed: {error}")))?;
    details
        .map(Json)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, format!("card not found: {name}")))
}

async fn get_game(State(state): State<WebState>, Path(game_id): Path<String>) -> Result<Json<GameDetailDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let metadata = state.games.game_metadata(game_id).await?;
    let loaded = state.games.game(game_id).is_ok();
    let live = loaded && !metadata.status.is_terminal();
    let setup = state.games.game_setup(game_id).await?.as_ref().map(GameSetupSummaryDto::from);
    Ok(Json(GameDetailDto {
        metadata: GameMetadataDto::from(&metadata),
        live,
        seat_lives: loaded.then(|| live_seat_lives(&state.games, game_id)).flatten(),
        setup,
    }))
}

async fn get_viewer(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<Value>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = resolve_viewer_token(&state, game_id, &headers, query.token.as_deref()).await?;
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
    let token = resolve_viewer_token(&state, game_id, &headers, query.token.as_deref()).await?;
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
    let token = resolve_viewer_token(&state, game_id, &headers, query.token.as_deref()).await?;
    let game = state.games.game(game_id)?;
    let viewer = game.viewer(token.as_ref())?;
    let page = HistoryPageRequest::new(query.offset.unwrap_or(0), page_limit(query.limit))?;
    let history = viewer.history(page).await?;
    Ok(Json(HistoryPageDto::from(&history)))
}

async fn get_messages(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<MessagesQuery>,
) -> Result<Json<MessagePageDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = resolve_viewer_token(&state, game_id, &headers, query.token.as_deref()).await?;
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
    let token = resolve_viewer_token(&state, game_id, &headers, query.token.as_deref()).await?;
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
    let token = resolve_viewer_token(&state, game_id, &headers, query.token.as_deref()).await?;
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
    let _ = require_admin_token(&state, game_id, &headers, query.token.as_deref(), false).await?;
    let status = state.games.resume_status(game_id).await?;
    Ok(Json(ResumeStatusResponse::from(&status)))
}

async fn post_resume(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<ResumeStatusResponse>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let _ = require_admin_token(&state, game_id, &headers, query.token.as_deref(), true).await?;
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
    let admin = require_admin_handle(&state, game_id, &headers, query.token.as_deref()).await?;
    admin.end_game().await?;
    Ok(Json(json!({ "ok": true })))
}

async fn admin_clear_round(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<Value>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let admin = require_admin_handle(&state, game_id, &headers, query.token.as_deref()).await?;
    let cleared = admin.clear_message_priority_round().await?;
    Ok(Json(json!({
        "ok": true,
        "cleared_round_id": cleared.map(|id| id.to_string()),
    })))
}

async fn admin_handoff(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<HandoffResponse>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let _ = require_admin_token(&state, game_id, &headers, query.token.as_deref(), false).await?;
    let _ = state.games.game_metadata(game_id).await?;
    let tokens = state.games.game_tokens(game_id).await?;
    Ok(Json(HandoffResponse {
        game_id: game_id.to_string(),
        seat_tokens: tokens.seat_tokens.iter().map(|token| token.as_str().to_owned()).collect(),
        seat_handles: tokens.seat_handles.iter().map(|handle| handle.as_str().to_owned()).collect(),
    }))
}

async fn admin_export(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<GameArchiveDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let _ = require_admin_token(&state, game_id, &headers, query.token.as_deref(), false).await?;
    let metadata = state.games.game_metadata(game_id).await?;
    let setup = state.games.game_setup(game_id).await?.as_ref().map(GameSetupSummaryDto::from);
    let actions = state.games.game_actions(game_id).await?;
    Ok(Json(GameArchiveDto {
        metadata: GameMetadataDto::from(&metadata),
        setup,
        actions: actions.iter().map(CommittedGameActionDto::from).collect(),
    }))
}

async fn get_thoughts(
    State(state): State<WebState>,
    headers: HeaderMap,
    Query(query): Query<ThoughtsQuery>,
) -> Result<Json<ThoughtPageDto>, ApiError> {
    let token = query_or_bearer_token(&headers, query.token.as_deref())
        .or_else(|| cookie_token(&headers))
        .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "seat token required"))?;
    let seat_token = SeatToken::new(token.as_str());
    let journal = state.thoughts.journal(&seat_token)?;
    let page = ThoughtPageRequest::new(query.after.map(ThoughtId::from_raw), page_limit(query.limit))?;
    let thoughts = journal.entries(page).await?;
    Ok(Json(ThoughtPageDto::from(&thoughts)))
}
