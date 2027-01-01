use std::{
    net::{IpAddr, SocketAddr},
    str::FromStr,
    sync::Arc,
    time::Duration,
};

use agent_knights_core::{
    CoreError, GameId, GameMetadata, GameOutcome, GameStateView, GameStatus, HistoryPageRequest,
    ListGamesRequest as CoreListGamesRequest, MessageId, MessagePage, MessagePageRequest, MessageRoundTrigger, NarrationSettings,
    SeatAgentSettings, SeatId, SeatToken, TableTalkMode, ThoughtId, ThoughtPageRequest, Token, TokenRole,
    pagination::MAX_PAGE_LIMIT,
};
use agent_knights_game::{
    AdminHandle, GameError, GameHandle, GameRuntimeSettings, GameService, GameSettingsPatch, PlaybackState, Viewer,
};
use agent_knights_mtg::CardIndex;
use agent_knights_thoughts::ThoughtService;
use agent_knights_wire::{
    CreateGameRequest, NarrationSettingsDto, SeatAgentSettingsDto, TableTalkModeRequest, resolve_page_limit,
};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{ConnectInfo, Extension, Path, Query, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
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
    auth::{ADMIN_SESSION_TTL_SECONDS, AdminAuth},
    cookies::{ADMIN_SESSION_COOKIE, CookieConfig, VIEWER_TOKEN_COOKIE, cookie_value},
    dto::*,
    tts::{TtsError, TtsOverrides, TtsService},
};

const SSE_POLL_INTERVAL: Duration = Duration::from_millis(500);
const ADMIN_CSRF_HEADER: &str = "x-ak-admin";
const WATCH_COOKIE_MAX_AGE_SECONDS: i64 = 86_400;
const UNKNOWN_PEER_KEY: &str = "unknown-peer";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AllowedOrigins {
    /// Same-origin only; no CORS layer is installed.
    SameOrigin,
    Any,
    List(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct WebConfig {
    pub cookies: CookieConfig,
    pub trusted_proxies: Vec<IpAddr>,
    pub allowed_origins: AllowedOrigins,
    /// Anonymous `POST /watch` issues a full-spectator cookie. Keep this
    /// configurable and document it when a deployment wants watch gated.
    pub public_watch: bool,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            cookies: CookieConfig::default(),
            trusted_proxies: vec![IpAddr::from([127, 0, 0, 1]), IpAddr::from([0, 0, 0, 0, 0, 0, 0, 1])],
            allowed_origins: AllowedOrigins::SameOrigin,
            public_watch: true,
        }
    }
}

impl WebConfig {
    pub fn from_env() -> Self {
        let mut config = Self::default();
        config.cookies = CookieConfig::from_env();
        if let Ok(raw) = std::env::var("AGENT_KNIGHTS_WEB_TRUSTED_PROXIES") {
            config.trusted_proxies = parse_trusted_proxies(&raw);
        }
        if let Ok(raw) = std::env::var("AGENT_KNIGHTS_WEB_ALLOWED_ORIGINS") {
            config.allowed_origins = parse_allowed_origins(&raw);
        }
        if let Ok(raw) = std::env::var("AGENT_KNIGHTS_WEB_PUBLIC_WATCH") {
            match parse_bool(&raw) {
                Some(value) => config.public_watch = value,
                None => eprintln!("warning: ignoring invalid AGENT_KNIGHTS_WEB_PUBLIC_WATCH={raw:?} (expected true/false)"),
            }
        }
        config
    }

    pub fn with_cookies(mut self, cookies: CookieConfig) -> Self {
        self.cookies = cookies;
        self
    }

    pub fn with_trusted_proxies(mut self, trusted_proxies: Vec<IpAddr>) -> Self {
        self.trusted_proxies = trusted_proxies;
        self
    }

    pub fn with_allowed_origins(mut self, allowed_origins: AllowedOrigins) -> Self {
        self.allowed_origins = allowed_origins;
        self
    }

    pub fn with_public_watch(mut self, public_watch: bool) -> Self {
        self.public_watch = public_watch;
        self
    }
}

fn parse_trusted_proxies(raw: &str) -> Vec<IpAddr> {
    if raw.trim().eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    raw.split(',')
        .filter_map(|entry| {
            let entry = entry.trim();
            if entry.is_empty() {
                return None;
            }
            match entry.parse::<IpAddr>() {
                Ok(ip) => Some(ip),
                Err(_) => {
                    eprintln!("warning: ignoring invalid trusted proxy address {entry:?}");
                    None
                }
            }
        })
        .collect()
}

fn parse_allowed_origins(raw: &str) -> AllowedOrigins {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return AllowedOrigins::SameOrigin;
    }
    if trimmed == "*" {
        return AllowedOrigins::Any;
    }
    AllowedOrigins::List(
        trimmed
            .split(',')
            .map(str::trim)
            .filter(|origin| !origin.is_empty())
            .map(str::to_owned)
            .collect(),
    )
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

#[derive(Clone)]
struct WebState {
    games: GameService,
    thoughts: ThoughtService,
    auth: AdminAuth,
    cards: CardIndex,
    config: WebConfig,
    tts: Option<Arc<TtsService>>,
    agent_settings_hook: Option<Arc<dyn Fn(GameId, Vec<SeatAgentSettings>) + Send + Sync>>,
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
        Self::with_config(games, thoughts, auth, WebConfig::from_env())
    }

    pub fn with_config(games: GameService, thoughts: ThoughtService, auth: AdminAuth, config: WebConfig) -> Self {
        let cards = CardIndex::new(games.catalog().cards_json_path().to_path_buf());
        Self {
            state: WebState {
                games,
                thoughts,
                auth,
                cards,
                config,
                tts: None,
                agent_settings_hook: None,
            },
        }
    }

    /// Attach a server-side TTS service; `None` keeps narration on the browser
    /// voice fallback.
    pub fn with_tts(mut self, tts: Option<Arc<TtsService>>) -> Self {
        self.state.tts = tts;
        self
    }

    /// Attach the integrated-agent reconcile hook invoked after an admin
    /// settings update changes per-seat agent mode or prompts. Presence also
    /// advertises agent availability in admin settings.
    pub fn with_agent_settings_hook(mut self, hook: Arc<dyn Fn(GameId, Vec<SeatAgentSettings>) + Send + Sync>) -> Self {
        self.state.agent_settings_hook = Some(hook);
        self
    }

    pub fn router(&self) -> Router {
        let router = Router::new()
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
            .route("/api/games/{game_id}/playback", get(get_playback))
            .route("/api/games/{game_id}/playback/frames/{index}", get(get_playback_frame))
            .route("/api/games/{game_id}/messages", get(get_messages))
            .route("/api/games/{game_id}/messages/{message_id}/audio", get(get_message_audio))
            .route("/api/games/{game_id}/actions", get(get_actions))
            .route("/api/games/{game_id}/events", get(get_events))
            .route("/api/games/{game_id}/resume", get(get_resume).post(post_resume))
            .route("/api/games/{game_id}/admin/end", post(admin_end))
            .route("/api/games/{game_id}/admin/clear-message-round", post(admin_clear_round))
            .route(
                "/api/games/{game_id}/admin/settings",
                get(admin_get_settings).post(admin_update_settings),
            )
            .route("/api/games/{game_id}/admin/handoff", get(admin_handoff))
            .route("/api/games/{game_id}/admin/export", get(admin_export))
            .route("/api/cards/{name}", get(get_card))
            .route("/api/thoughts", get(get_thoughts))
            .fallback(crate::assets::client_assets_handler)
            .with_state(self.state.clone());
        match cors_layer(&self.state.config.allowed_origins) {
            Some(cors) => router.layer(cors),
            None => router,
        }
    }

    pub async fn serve(&self, listener: TcpListener) -> std::io::Result<()> {
        axum::serve(listener, self.router().into_make_service_with_connect_info::<SocketAddr>()).await
    }
}

fn cors_layer(origins: &AllowedOrigins) -> Option<CorsLayer> {
    let allow_origin = match origins {
        AllowedOrigins::SameOrigin => return None,
        AllowedOrigins::Any => tower_http::cors::AllowOrigin::from(Any),
        AllowedOrigins::List(origins) => {
            let values: Vec<HeaderValue> = origins
                .iter()
                .filter_map(|origin| match HeaderValue::from_str(origin) {
                    Ok(value) => Some(value),
                    Err(_) => {
                        eprintln!("warning: ignoring invalid allowed origin {origin:?}");
                        None
                    }
                })
                .collect();
            if values.is_empty() {
                return None;
            }
            tower_http::cors::AllowOrigin::from(values)
        }
    };
    Some(
        CorsLayer::new()
            .allow_origin(allow_origin)
            .allow_methods([Method::GET, Method::POST])
            .allow_headers([
                header::AUTHORIZATION,
                header::CONTENT_TYPE,
                HeaderName::from_static(ADMIN_CSRF_HEADER),
            ]),
    )
}

struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    fn bad_request(message: impl Into<String>) -> Self { Self::new(StatusCode::BAD_REQUEST, "bad_request", message) }

    fn unauthorized(message: impl Into<String>) -> Self { Self::new(StatusCode::UNAUTHORIZED, "unauthorized", message) }

    fn forbidden(message: impl Into<String>) -> Self { Self::new(StatusCode::FORBIDDEN, "forbidden", message) }

    fn not_found(message: impl Into<String>) -> Self { Self::new(StatusCode::NOT_FOUND, "not_found", message) }

    fn conflict(message: impl Into<String>) -> Self { Self::new(StatusCode::CONFLICT, "conflict", message) }

    fn too_many_requests(message: impl Into<String>) -> Self {
        Self::new(StatusCode::TOO_MANY_REQUESTS, "too_many_requests", message)
    }

    fn unavailable(message: impl Into<String>) -> Self { Self::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable", message) }

    fn internal() -> Self { Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "internal server error") }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message, "code": self.code }))).into_response()
    }
}

impl From<CoreError> for ApiError {
    fn from(error: CoreError) -> Self {
        let (status, code) = match &error {
            CoreError::GameNotFound(_) => (StatusCode::NOT_FOUND, "game_not_found"),
            CoreError::GameNotResumable(_) => (StatusCode::CONFLICT, "game_not_resumable"),
            CoreError::GameNotReplayable { .. } => (StatusCode::CONFLICT, "game_not_replayable"),
            CoreError::GameFinished => (StatusCode::CONFLICT, "game_finished"),
            CoreError::StaleGameAction(_) => (StatusCode::CONFLICT, "stale_game_action"),
            CoreError::NoPendingGameAction => (StatusCode::CONFLICT, "no_pending_game_action"),
            CoreError::PendingPlayerMismatch { .. } => (StatusCode::CONFLICT, "pending_player_mismatch"),
            CoreError::NotYourMessagePriority { .. } => (StatusCode::CONFLICT, "not_your_message_priority"),
            CoreError::MessageRoundBusy => (StatusCode::CONFLICT, "message_round_busy"),
            CoreError::TableTalkInProgress => (StatusCode::CONFLICT, "table_talk_in_progress"),
            CoreError::MessagePriorityExpired => (StatusCode::CONFLICT, "message_priority_expired"),
            CoreError::InvalidToken | CoreError::ExpiredToken => (StatusCode::UNAUTHORIZED, "invalid_token"),
            CoreError::WrongTokenScope => (StatusCode::FORBIDDEN, "wrong_token_scope"),
            CoreError::InvalidGameAction { .. } => (StatusCode::BAD_REQUEST, "invalid_game_action"),
            CoreError::ActionRejected(_) => (StatusCode::BAD_REQUEST, "action_rejected"),
            CoreError::InvalidGameSetup { .. } => (StatusCode::BAD_REQUEST, "invalid_game_setup"),
            CoreError::InvalidPagination(_) => (StatusCode::BAD_REQUEST, "invalid_pagination"),
            CoreError::Storage(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
        };
        let message = match &error {
            CoreError::Storage(_) => {
                eprintln!("agent-knights web internal storage error: {error}");
                "internal server error".to_owned()
            }
            CoreError::GameNotFound(_)
            | CoreError::GameNotResumable(_)
            | CoreError::GameNotReplayable { .. }
            | CoreError::GameFinished
            | CoreError::StaleGameAction(_)
            | CoreError::NoPendingGameAction
            | CoreError::PendingPlayerMismatch { .. }
            | CoreError::NotYourMessagePriority { .. }
            | CoreError::MessageRoundBusy
            | CoreError::TableTalkInProgress
            | CoreError::MessagePriorityExpired
            | CoreError::InvalidToken
            | CoreError::ExpiredToken
            | CoreError::WrongTokenScope
            | CoreError::InvalidGameAction { .. }
            | CoreError::ActionRejected(_)
            | CoreError::InvalidGameSetup { .. }
            | CoreError::InvalidPagination(_) => error.to_string(),
        };
        Self::new(status, code, message)
    }
}

impl From<GameError> for ApiError {
    fn from(error: GameError) -> Self {
        match error {
            GameError::Core(error) => ApiError::from(error),
            GameError::Mtg(error) => ApiError::conflict(error.to_string()),
            GameError::Engine(error) => {
                eprintln!("agent-knights web internal engine error: {error}");
                ApiError::internal()
            }
        }
    }
}

fn parse_game_id(raw: &str) -> Result<GameId, ApiError> {
    GameId::from_str(raw).map_err(|_| ApiError::bad_request("invalid game id"))
}

fn query_or_bearer_token(headers: &HeaderMap, query_token: Option<&str>) -> Option<Token> {
    if let Some(raw) = query_token.map(str::trim).filter(|value| !value.is_empty()) {
        return Some(Token::new(raw));
    }
    let auth = headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok())?;
    agent_knights_wire::bearer_token(auth).map(Token::new)
}

fn cookie_token(headers: &HeaderMap) -> Option<Token> {
    let cookie_header = headers.get(header::COOKIE).and_then(|value| value.to_str().ok())?;
    cookie_value(cookie_header, VIEWER_TOKEN_COOKIE).map(Token::new)
}

fn admin_session_id(headers: &HeaderMap) -> Option<String> {
    let cookie_header = headers.get(header::COOKIE).and_then(|value| value.to_str().ok())?;
    cookie_value(cookie_header, ADMIN_SESSION_COOKIE).map(str::to_owned)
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
        Err(ApiError::forbidden("missing X-AK-Admin header"))
    }
}

fn require_admin_session(state: &WebState, headers: &HeaderMap) -> Result<(), ApiError> {
    if !admin_session_valid(state, headers) {
        return Err(ApiError::unauthorized("admin session required"));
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
        return Err(ApiError::forbidden("admin token required for this game"));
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
    Err(ApiError::unauthorized("admin token required"))
}

async fn require_admin_handle(
    state: &WebState,
    game_id: GameId,
    headers: &HeaderMap,
    query_token: Option<&str>,
    require_csrf: bool,
) -> Result<AdminHandle, ApiError> {
    let token = require_admin_token(state, game_id, headers, query_token, require_csrf).await?;
    let game = state.games.game(game_id)?;
    match game.viewer(Some(&token))? {
        Viewer::Admin(admin) => Ok(admin),
        Viewer::Public(_) | Viewer::Seat(_) | Viewer::Spectator(_) => {
            Err(ApiError::forbidden("admin token required for this game"))
        }
    }
}

/// Trust `X-Forwarded-For` only when the socket peer is a configured proxy,
/// and take the rightmost untrusted hop (what the proxy appended), never the
/// leftmost client-supplied value.
fn login_rate_key(headers: &HeaderMap, peer: Option<IpAddr>, config: &WebConfig) -> String {
    let Some(peer) = peer else {
        return UNKNOWN_PEER_KEY.to_owned();
    };
    if !config.trusted_proxies.contains(&peer) {
        return peer.to_string();
    }
    let Some(value) = headers.get("x-forwarded-for").and_then(|value| value.to_str().ok()) else {
        return peer.to_string();
    };
    for entry in value.rsplit(',').map(str::trim).filter(|entry| !entry.is_empty()) {
        match entry.parse::<IpAddr>() {
            Ok(ip) if config.trusted_proxies.contains(&ip) => continue,
            _ => return entry.to_owned(),
        }
    }
    peer.to_string()
}

fn peer_ip(peer: &Option<Extension<ConnectInfo<SocketAddr>>>) -> Option<IpAddr> {
    peer.as_ref().map(|Extension(ConnectInfo(addr))| addr.ip())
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
    latest: Option<bool>,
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

async fn health() -> Json<Value> { Json(json!({"ok": true})) }

async fn auth_login(
    State(state): State<WebState>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    Json(request): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    let key = login_rate_key(&headers, peer_ip(&peer), &state.config);
    if !state.auth.begin_login_attempt(&key) {
        return Err(ApiError::too_many_requests("too many failed login attempts; try again later"));
    }
    if !state.auth.is_configured() {
        return Err(ApiError::unavailable(
            "admin login is not configured (set AGENT_KNIGHTS_ADMIN_USERNAME and AGENT_KNIGHTS_ADMIN_PASSWORD_HASH)",
        ));
    }
    let username = request.username.trim();
    if !state.auth.verify_credentials(username, &request.password) {
        tokio::time::sleep(Duration::from_millis(250)).await;
        return Err(ApiError::unauthorized("invalid username or password"));
    }
    state.auth.complete_login_success(&key);
    let session_id = state.auth.create_session();
    let body = AuthMeResponse {
        admin: true,
        username: Some(username.to_owned()),
    };
    Ok((
        [(
            header::SET_COOKIE,
            state
                .config
                .cookies
                .set_cookie_header(ADMIN_SESSION_COOKIE, &session_id, ADMIN_SESSION_TTL_SECONDS),
        )],
        Json(body),
    )
        .into_response())
}

async fn auth_logout(State(state): State<WebState>, headers: HeaderMap) -> Response {
    if let Some(session_id) = admin_session_id(&headers) {
        state.auth.destroy_session(&session_id);
    }
    (
        [(
            header::SET_COOKIE,
            state.config.cookies.clear_cookie_header(ADMIN_SESSION_COOKIE),
        )],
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

fn live_seat_lives(game: Option<&GameHandle>) -> Result<Option<Vec<SeatLifeDto>>, GameError> {
    let Some(game) = game else {
        return Ok(None);
    };
    let viewer = game.viewer(None)?;
    let state = viewer.state();
    let public = match &state {
        GameStateView::Public(state) => state,
        GameStateView::Seat(state) => &state.public,
        GameStateView::Full(state) => &state.public,
    };
    Ok(Some(
        public
            .players
            .iter()
            .map(|player| SeatLifeDto {
                seat: player.seat.index(),
                life: player.life,
            })
            .collect(),
    ))
}

async fn list_games(
    State(state): State<WebState>,
    Query(query): Query<PageQuery>,
) -> Result<Json<GameListPageResponse>, ApiError> {
    let offset = query.offset.unwrap_or(0);
    let request = CoreListGamesRequest::new(offset, resolve_page_limit(query.limit)?)?;
    let page = state.games.games(request).await?;
    let mut games = Vec::with_capacity(page.games.len());
    for metadata in &page.games {
        let handle = state.games.game(metadata.game_id).ok();
        let live = handle.is_some() && !metadata.is_terminal();
        let seat_lives = live_seat_lives(handle.as_ref())?;
        games.push(GameListEntryDto {
            metadata: GameMetadataDto::from(metadata),
            live,
            seat_lives,
        });
    }
    let creating = if offset == 0 {
        state
            .games
            .creating_games()
            .iter()
            .map(CreateStatusResponse::browser)
            .collect()
    } else {
        Vec::new()
    };
    Ok(Json(GameListPageResponse {
        games,
        creating,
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
    let setup = request
        .into_setup()
        .map_err(|error| ApiError::bad_request(error.to_string()))?;
    let status = state.games.start_create_game(setup).await?;
    Ok(Json(CreateStatusResponse::browser(&status)))
}

async fn get_create_status(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<CreateStatusResponse>, ApiError> {
    if !admin_session_valid(&state, &headers) {
        return Err(ApiError::unauthorized("admin session required"));
    }
    let game_id = parse_game_id(&game_id)?;
    let status = state.games.create_status(game_id).await?;
    Ok(Json(CreateStatusResponse::browser(&status)))
}

async fn watch_game(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !state.config.public_watch {
        require_admin_session(&state, &headers)?;
    }
    let game_id = parse_game_id(&game_id)?;
    let _ = state.games.game_metadata(game_id).await?;
    let tokens = state.games.game_tokens(game_id).await?;
    let cookie = state.config.cookies.set_cookie_header(
        VIEWER_TOKEN_COOKIE,
        tokens.spectator_token.as_str(),
        WATCH_COOKIE_MAX_AGE_SECONDS,
    );
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({ "ok": true }))).into_response())
}

async fn get_card(State(state): State<WebState>, Path(name): Path<String>) -> Result<Response, ApiError> {
    let cards = state.cards.clone();
    let lookup_name = name.clone();
    let details = tokio::task::spawn_blocking(move || cards.lookup(&lookup_name))
        .await
        .map_err(|error| {
            eprintln!("agent-knights web card lookup task failed: {error}");
            ApiError::internal()
        })?;
    let details = details.map_err(|error| {
        eprintln!("agent-knights web card lookup failed: {error}");
        ApiError::internal()
    })?;
    let Some(card) = details else {
        return Err(ApiError::not_found(format!("card not found: {name}")));
    };
    Ok(Json(card.as_ref()).into_response())
}

async fn get_game(State(state): State<WebState>, Path(game_id): Path<String>) -> Result<Json<GameDetailDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let handle = state.games.game(game_id).ok();
    let metadata = match &handle {
        Some(handle) => handle.metadata(),
        None => state.games.game_metadata(game_id).await?,
    };
    let live = handle.is_some() && !metadata.is_terminal();
    let seat_lives = live_seat_lives(handle.as_ref())?;
    let setup = state.games.game_setup(game_id).await?.as_ref().map(GameSetupSummaryDto::from);
    Ok(Json(GameDetailDto {
        metadata: GameMetadataDto::from(&metadata),
        live,
        seat_lives,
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
    let state_view = viewer.state();
    Ok(Json(GameStateViewDto::from(&state_view)))
}

async fn get_playback(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
) -> Result<Json<PlaybackStatusDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let status = state.games.playback_status(game_id).await?;
    Ok(Json(PlaybackStatusDto::from(&status)))
}

async fn get_playback_frame(
    State(state): State<WebState>,
    Path((game_id, index)): Path<(String, String)>,
) -> Result<Json<GameStateViewDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let index = index
        .parse::<usize>()
        .map_err(|_| ApiError::bad_request("invalid playback frame index"))?;
    let status = state.games.playback_status(game_id).await?;
    match status.state {
        PlaybackState::Ready => {}
        PlaybackState::Building => return Err(ApiError::conflict("playback track is still building")),
        PlaybackState::Failed => {
            return Err(ApiError::conflict(
                status.message.unwrap_or_else(|| "playback track failed".to_owned()),
            ));
        }
    }
    let track = status
        .track
        .ok_or_else(|| ApiError::conflict("playback track is not ready"))?;
    let frame = track
        .frames
        .get(index)
        .ok_or_else(|| ApiError::not_found("playback frame not found"))?;
    let view = GameStateView::Public(frame.state.clone());
    Ok(Json(GameStateViewDto::from(&view)))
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
    let page = HistoryPageRequest::new(query.offset.unwrap_or(0), resolve_page_limit(query.limit)?)?;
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
    let limit = resolve_page_limit(query.limit)?;
    let page = match (query.after, query.latest) {
        (Some(_), Some(true)) => return Err(ApiError::bad_request("after and latest cannot be combined")),
        (_, Some(true)) => MessagePageRequest::latest(limit)?,
        (after, _) => MessagePageRequest::new(after.map(MessageId::from_raw), limit)?,
    };
    let messages = viewer.messages(page)?;
    let mut dto = MessagePageDto::from(&messages);
    dto.tts_enabled = state.tts.is_some() && game.tts_enabled();
    Ok(Json(dto))
}

async fn get_message_audio(
    State(state): State<WebState>,
    Path((game_id, message_id)): Path<(String, String)>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Response, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let message_id = MessageId::from_raw(
        message_id
            .parse::<u64>()
            .map_err(|_| ApiError::bad_request("invalid message id"))?,
    );
    let token = resolve_viewer_token(&state, game_id, &headers, query.token.as_deref()).await?;
    let game = state.games.game(game_id)?;
    let viewer = game.viewer(token.as_ref())?;
    let message = viewer
        .message(message_id)?
        .ok_or_else(|| ApiError::not_found("message not found"))?;
    let Some(tts) = state.tts.as_ref() else {
        return Err(ApiError::unavailable("tts is not configured"));
    };
    let settings = game.runtime_settings();
    let overrides = match &settings.tts {
        NarrationSettings::Disabled => return Err(ApiError::not_found("text-to-speech is disabled for this game")),
        NarrationSettings::Enabled { speed, instructions } => TtsOverrides {
            speed: *speed,
            instructions: instructions.as_deref(),
        },
    };
    let audio = tts
        .clip_for_with(message.seat.index(), &message.text, overrides)
        .await
        .map_err(|error| match error {
            TtsError::EmptyText => ApiError::not_found("message has no speakable text"),
            TtsError::RateLimited => ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "tts_rate_limited",
                "text-to-speech is rate limited",
            ),
            TtsError::Failed => ApiError::unavailable("text-to-speech is unavailable"),
        })?;
    let etag = audio.etag();
    let not_modified = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.split(',').any(|candidate| candidate.trim() == etag.as_str()));
    let mut response = Response::new(if not_modified {
        Body::empty()
    } else {
        Body::from(Bytes::from(audio.bytes))
    });
    *response.status_mut() = if not_modified {
        StatusCode::NOT_MODIFIED
    } else {
        StatusCode::OK
    };
    let response_headers = response.headers_mut();
    response_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&audio.content_type).unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    response_headers.insert(header::ETAG, HeaderValue::from_str(&etag).map_err(|_| ApiError::internal())?);
    let cache_control = format!("private, max-age={}", tts.cache_max_age_seconds());
    response_headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_str(&cache_control).map_err(|_| ApiError::internal())?,
    );
    response_headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(response)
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
            let actions = handle.get_game_actions();
            Ok(Json(GameActionsViewDto::from(&actions)))
        }
        Viewer::Public(_) | Viewer::Spectator(_) | Viewer::Admin(_) => {
            Err(ApiError::forbidden("seat token required for game actions"))
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct SseFingerprint {
    updated_at: chrono::DateTime<chrono::Utc>,
    status: GameStatus,
    round: u32,
    turn: u32,
    phase: String,
    step: Option<String>,
    active_seat: Option<SeatId>,
    priority_seat: Option<SeatId>,
    pending_seat: Option<SeatId>,
    outcome: Option<GameOutcome>,
    error: Option<String>,
    message_count: usize,
    last_message_id: Option<u64>,
    round_view: Option<(String, usize, u64, chrono::DateTime<chrono::Utc>, MessageRoundTrigger)>,
    tts_enabled: bool,
}

impl SseFingerprint {
    fn new(metadata: &GameMetadata, messages: &MessagePage, tts_enabled: bool) -> Self {
        let last_message_id = messages.messages.last().map(|message| message.message_id.raw());
        let round_view = messages.round.as_ref().map(|round| {
            (
                round.round_id.to_string(),
                round.current_responder.index(),
                round.last_message_id.raw(),
                round.expires_at,
                round.trigger,
            )
        });
        Self {
            updated_at: metadata.updated_at,
            status: metadata.status(),
            round: metadata.round,
            turn: metadata.turn,
            phase: metadata.phase.clone(),
            step: metadata.step.clone(),
            active_seat: metadata.active_seat,
            priority_seat: metadata.priority_seat,
            pending_seat: metadata.pending_seat,
            outcome: metadata.terminal.as_ref().and_then(|terminal| terminal.outcome()).cloned(),
            error: metadata
                .terminal
                .as_ref()
                .and_then(|terminal| terminal.error())
                .map(str::to_owned),
            message_count: messages.messages.len(),
            last_message_id,
            round_view,
            tts_enabled,
        }
    }
}

struct SseState {
    game: GameHandle,
    token: Option<Token>,
    last: Option<SseFingerprint>,
    interval: tokio::time::Interval,
    tts_available: bool,
}

async fn sse_tick(mut state: SseState) -> Option<(Result<Event, std::io::Error>, SseState)> {
    state.interval.tick().await;
    let Ok(viewer) = state.game.viewer(state.token.as_ref()) else {
        return None;
    };
    let metadata = state.game.metadata();
    let messages = match viewer.messages(MessagePageRequest::latest(MAX_PAGE_LIMIT).ok()?) {
        Ok(messages) => messages,
        Err(_) => return None,
    };
    let tts_enabled = state.tts_available && state.game.tts_enabled();
    let fingerprint = SseFingerprint::new(&metadata, &messages, tts_enabled);
    if state.last.as_ref() == Some(&fingerprint) {
        return Some((Ok(Event::default().comment("keepalive")), state));
    }
    let state_view = viewer.state();
    let mut message_page = MessagePageDto::from(&messages);
    message_page.tts_enabled = tts_enabled;
    let payload = json!({
        "metadata": GameMetadataDto::from(&metadata),
        "state": GameStateViewDto::from(&state_view),
        "messages": message_page,
    });
    match serde_json::to_string(&payload) {
        Ok(text) => {
            state.last = Some(fingerprint);
            Some((Ok(Event::default().event("update").data(text)), state))
        }
        Err(error) => Some((Err(std::io::Error::other(format!("serialize SSE payload: {error}"))), state)),
    }
}

async fn get_events(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Sse<impl Stream<Item = Result<Event, std::io::Error>>>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let token = resolve_viewer_token(&state, game_id, &headers, query.token.as_deref()).await?;
    let game = state.games.game(game_id)?;
    let viewer = game.viewer(token.as_ref())?;
    let _ = viewer.state();
    let mut interval = tokio::time::interval(SSE_POLL_INTERVAL);
    interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let initial = SseState {
        game,
        token,
        last: None,
        interval,
        tts_available: state.tts.is_some(),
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
    let admin = require_admin_handle(&state, game_id, &headers, query.token.as_deref(), true).await?;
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
    let admin = require_admin_handle(&state, game_id, &headers, query.token.as_deref(), true).await?;
    let cleared = admin.clear_message_priority_round().await?;
    Ok(Json(json!({
        "ok": true,
        "cleared_round_id": cleared.map(|id| id.to_string()),
    })))
}

fn admin_settings_dto(state: &WebState, settings: GameRuntimeSettings) -> AdminGameSettingsDto {
    let (default_speed, default_instructions) = match state.tts.as_deref() {
        Some(tts) => (tts.default_speed(), tts.default_instructions()),
        None => (crate::tts::DEFAULT_SPEED, Some(crate::tts::DEFAULT_INSTRUCTIONS)),
    };
    let default_instructions = default_instructions.unwrap_or_default().to_owned();
    let (tts_enabled, speed_override, instructions_override) = match settings.tts {
        NarrationSettings::Disabled => (false, None, None),
        NarrationSettings::Enabled { speed, instructions } => (true, speed, instructions),
    };
    AdminGameSettingsDto {
        table_talk: TableTalkModeDto::from(settings.table_talk),
        message_timeout_ms: settings.message_timeout.num_milliseconds(),
        action_timeout_ms: settings.action_timeout.num_milliseconds(),
        tts: AdminTtsSettingsDto {
            enabled: tts_enabled,
            available: state.tts.is_some(),
            speed: speed_override.unwrap_or(default_speed),
            instructions: instructions_override.unwrap_or_else(|| default_instructions.clone()),
            default_speed,
            default_instructions,
        },
        agents_available: state.agent_settings_hook.is_some(),
        seat_agents: settings.seat_agents.iter().map(SeatAgentSettingsDto::from).collect(),
    }
}

async fn admin_get_settings(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Result<Json<AdminGameSettingsDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let admin = require_admin_handle(&state, game_id, &headers, query.token.as_deref(), false).await?;
    Ok(Json(admin_settings_dto(&state, admin.settings())))
}

#[derive(Debug, Deserialize)]
struct UpdateGameSettingsRequest {
    table_talk: Option<TableTalkModeRequest>,
    message_timeout_ms: Option<u64>,
    action_timeout_ms: Option<u64>,
    tts: Option<NarrationSettingsDto>,
    seat_agents: Option<Vec<SeatAgentSettingsDto>>,
}

impl UpdateGameSettingsRequest {
    fn into_patch(self) -> Result<GameSettingsPatch, ApiError> {
        let message_timeout = self
            .message_timeout_ms
            .map(|milliseconds| {
                i64::try_from(milliseconds)
                    .map(chrono::Duration::milliseconds)
                    .map_err(|_| ApiError::bad_request("message_timeout_ms is too large"))
            })
            .transpose()?;
        let action_timeout = self
            .action_timeout_ms
            .map(|milliseconds| {
                i64::try_from(milliseconds)
                    .map(chrono::Duration::milliseconds)
                    .map_err(|_| ApiError::bad_request("action_timeout_ms is too large"))
            })
            .transpose()?;
        Ok(GameSettingsPatch {
            table_talk: self.table_talk.map(TableTalkMode::from),
            message_timeout,
            action_timeout,
            tts: self.tts.map(NarrationSettings::from),
            seat_agents: self
                .seat_agents
                .map(|agents| agents.into_iter().map(SeatAgentSettings::from).collect()),
        })
    }
}

async fn admin_update_settings(
    State(state): State<WebState>,
    Path(game_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    Json(request): Json<UpdateGameSettingsRequest>,
) -> Result<Json<AdminGameSettingsDto>, ApiError> {
    let game_id = parse_game_id(&game_id)?;
    let admin = require_admin_handle(&state, game_id, &headers, query.token.as_deref(), true).await?;
    let settings = admin.update_settings(request.into_patch()?).await?;
    if let Some(hook) = &state.agent_settings_hook {
        hook(game_id, settings.seat_agents.clone());
    }
    Ok(Json(admin_settings_dto(&state, settings)))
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
        .ok_or_else(|| ApiError::unauthorized("seat token required"))?;
    let seat_token = SeatToken::new(token.as_str());
    let journal = state.thoughts.journal(&seat_token)?;
    let page = ThoughtPageRequest::new(query.after.map(ThoughtId::from_raw), resolve_page_limit(query.limit)?)?;
    let thoughts = journal.entries(page).await?;
    Ok(Json(ThoughtPageDto::from(&thoughts)))
}
