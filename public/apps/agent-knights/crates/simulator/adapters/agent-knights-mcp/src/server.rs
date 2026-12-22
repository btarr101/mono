use std::{str::FromStr, sync::Arc};

use agent_knights_core::{
    CoreError, GameActionId, GameActionsView, GameId, GameMessage, GameStateView, HistoryPageRequest,
    ListGamesRequest as CoreListGamesRequest, MessageId, MessagePageRequest, MessageRoundView, SeatToken, TableTalkMode,
    ThoughtId, ThoughtPageRequest, Token, UpdateBatch, UpdateCursor, UpdateEvent,
    pagination::{DEFAULT_PAGE_LIMIT, MAX_PAGE_LIMIT},
};
use agent_knights_game::{GameError, GameHandle, GameService, SeatHandle};
use agent_knights_thoughts::ThoughtService;
use chrono::Duration;
use rmcp::{
    ServerHandler,
    handler::server::{router::prompt::PromptRouter, wrapper::Parameters},
    model::{Implementation, PromptMessage, Role, ServerCapabilities, ServerConfig},
    prompt, prompt_handler, prompt_router, tool, tool_handler, tool_router,
    transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{auth::AdminAuthContext, dto::*};

const DEFAULT_UPDATES_TIMEOUT_MS: u64 = 30_000;
const SERVER_INSTRUCTIONS: &str = include_str!("../prompts/server-instructions.md");
const SUBMIT_GAME_ACTION_DESCRIPTION: &str = include_str!("../prompts/submit-game-action.md");
const SEAT_AGENT_PROMPT: &str = include_str!("../prompts/seat-agent-prompt.md");

#[derive(Clone)]
pub struct AgentKnightsMcpServer {
    games: GameService,
    thoughts: ThoughtService,
    admin_api_key: Option<Arc<str>>,
    prompt_router: PromptRouter<Self>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct SeatAgentPromptArgs {
    seat: Option<String>,
    player_name: Option<String>,
    color: Option<String>,
    deck_name: Option<String>,
}

/// Wire encoding for tool results. TOON is the default (fewer tokens for LLM agents);
/// JSON suits programmatic clients such as scripted pilots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResultFormat {
    #[default]
    Toon,
    Json,
}

static RESULT_FORMAT: std::sync::OnceLock<ResultFormat> = std::sync::OnceLock::new();

/// Sets the process-wide tool result encoding. Call once before serving; later calls are ignored.
pub fn set_result_format(format: ResultFormat) { let _ = RESULT_FORMAT.set(format); }

fn to_toon<T: Serialize>(value: &T) -> Result<String, String> {
    match RESULT_FORMAT.get().copied().unwrap_or_default() {
        ResultFormat::Toon => toon_format::encode_default(value).map_err(|error| format!("encode TOON response: {error}")),
        ResultFormat::Json => serde_json::to_string(value).map_err(|error| format!("encode JSON response: {error}")),
    }
}

fn parse_game_id(raw: &str) -> Result<GameId, String> {
    GameId::from_str(raw).map_err(|error| format!("invalid game_id: {error}"))
}

fn parse_action_id(raw: &str) -> Result<GameActionId, String> {
    GameActionId::from_str(raw).map_err(|error| format!("invalid action_id: {error}"))
}

fn page_limit(limit: Option<usize>) -> usize { limit.unwrap_or(DEFAULT_PAGE_LIMIT).min(MAX_PAGE_LIMIT) }

fn recent_message_context(game: &GameHandle, round: &MessageRoundView) -> Vec<GameMessage> {
    let last_id = round.last_message_id.raw();
    if last_id == 0 {
        return Vec::new();
    }
    let after = MessageId::from_raw(last_id.saturating_sub(2));
    let Ok(request) = MessagePageRequest::new(Some(after), 5) else {
        return Vec::new();
    };
    let Ok(viewer) = game.viewer(None) else {
        return Vec::new();
    };
    let Ok(page) = viewer.messages(request) else {
        return Vec::new();
    };
    let mut messages: Vec<GameMessage> = page
        .messages
        .into_iter()
        .filter(|message| message.message_id.raw() <= last_id)
        .collect();
    if messages.len() > 2 {
        messages.drain(0..messages.len() - 2);
    }
    messages
}

fn empty_update_batch(game: &GameHandle, cursor: Option<UpdateCursor>) -> Result<UpdateBatch, String> {
    let metadata = game.metadata().map_err(|error| error.to_string())?;
    Ok(UpdateBatch {
        cursor: cursor.unwrap_or_else(|| UpdateCursor::from_raw(0)),
        events: Vec::new(),
        status: metadata.status,
        metadata,
    })
}

fn is_base64url(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn contains_jwt_like(text: &str) -> bool {
    for (start, _) in text.match_indices("eyJ") {
        let rest = &text[start..];
        let Some(first_dot) = rest.find('.') else {
            continue;
        };
        if first_dot < 8 || !is_base64url(&rest[..first_dot]) {
            continue;
        }
        let after_first = &rest[first_dot + 1..];
        let Some(second_dot) = after_first.find('.') else {
            continue;
        };
        if second_dot < 8 || !is_base64url(&after_first[..second_dot]) {
            continue;
        }
        let signature = &after_first[second_dot + 1..];
        let signature_len = signature
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-' || *byte == b'_')
            .count();
        if signature_len >= 8 {
            return true;
        }
    }
    false
}

fn contains_seat_handle_like(text: &str) -> bool {
    for (start, _) in text.match_indices("ak1.") {
        let rest = &text[start..];
        let candidate = rest
            .bytes()
            .take_while(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'.')
            .count();
        if candidate >= 8 && rest[..candidate].matches('.').count() >= 3 {
            return true;
        }
    }
    false
}

fn normalize_token_arg(raw: String) -> String {
    let trimmed = raw.trim().trim_matches(['"', '\'']).trim();
    for prefix in ["Bearer ", "bearer ", "BEARER "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return rest.trim().to_owned();
        }
    }
    trimmed.to_owned()
}

fn render_seat_prompt(args: &SeatAgentPromptArgs) -> String {
    SEAT_AGENT_PROMPT
        .replace("{{SEAT}}", args.seat.as_deref().unwrap_or("{{SEAT}}"))
        .replace("{{PLAYER_NAME}}", args.player_name.as_deref().unwrap_or("{{PLAYER_NAME}}"))
        .replace("{{COLOR}}", args.color.as_deref().unwrap_or("{{COLOR}}"))
        .replace("{{DECK_NAME}}", args.deck_name.as_deref().unwrap_or("{{DECK_NAME}}"))
}

#[tool_router]
impl AgentKnightsMcpServer {
    pub fn new(games: GameService, thoughts: ThoughtService) -> Self {
        Self {
            games,
            thoughts,
            admin_api_key: None,
            prompt_router: Self::prompt_router(),
        }
    }

    pub fn with_admin_api_key(mut self, admin_api_key: impl Into<Arc<str>>) -> Self {
        self.admin_api_key = Some(admin_api_key.into());
        self
    }

    fn require_admin(&self, auth: &AdminAuthContext) -> Result<(), String> { auth.verify(self.admin_api_key.as_deref()) }

    fn resolve_seat_token(&self, explicit: Option<String>) -> Result<SeatToken, String> {
        explicit
            .map(normalize_token_arg)
            .filter(|raw| !raw.is_empty())
            .map(SeatToken::new)
            .ok_or_else(|| "seat_token is required".to_owned())
    }

    fn resolve_seat(
        &self,
        game_id: Option<String>,
        seat_token: Option<String>,
    ) -> Result<(SeatToken, GameHandle, SeatHandle), String> {
        let token = self.resolve_seat_token(seat_token)?;
        let game_id = match game_id {
            Some(raw) => parse_game_id(&raw)?,
            None => {
                self.games
                    .verify_seat_scope(&token)
                    .map_err(|error| error.to_string())?
                    .game_id
            }
        };
        let game = self.games.game(game_id).map_err(|error| error.to_string())?;
        let seat = game.seat(&token).map_err(|error| error.to_string())?;
        Ok((token, game, seat))
    }

    fn resolve_viewer_game(&self, game_id: Option<String>, token: Option<String>) -> Result<(GameHandle, Option<Token>), String> {
        let token = token.map(normalize_token_arg).filter(|raw| !raw.is_empty()).map(Token::new);
        let game_id = match game_id {
            Some(raw) => parse_game_id(&raw)?,
            None => {
                let token = token
                    .as_ref()
                    .ok_or_else(|| "game_id is required unless a token is supplied".to_owned())?;
                self.games.verify_token(token).map_err(|error| error.to_string())?.game_id
            }
        };
        let game = self.games.game(game_id).map_err(|error| error.to_string())?;
        Ok((game, token))
    }

    fn resolve_game_id(&self, game_id: Option<String>) -> Result<GameId, String> {
        game_id
            .as_deref()
            .ok_or_else(|| "game_id is required".to_owned())
            .and_then(parse_game_id)
    }

    fn ensure_no_token_leak(&self, text: &str, extra_tokens: &[&str]) -> Result<(), String> {
        if extra_tokens.iter().any(|token| !token.is_empty() && text.contains(*token))
            || contains_jwt_like(text)
            || contains_seat_handle_like(text)
        {
            return Err("tokens may not appear in thoughts or messages (including ak1. seat handles)".to_owned());
        }
        Ok(())
    }

    #[tool(
        description = "Start creating a live Commander game in the background from deck inputs; returns game_id and progress immediately. Poll get_create_status until state is ready for game metadata plus one seat token and one short seat_handle (ak1.…) per seat, a spectator token, and an admin token. Prefer seat_handles in agent prompts and pass one as seat_token; game_id is optional when using a handle. Optional table_talk (off|turn_start|round_boundary|significant_event) controls server-opened message windows; defaults to round_boundary. Optional message_timeout_ms defaults to 60000; optional action_timeout_ms defaults to 120000 (0 disables the pending-action timer)."
    )]
    pub async fn create_game(
        &self,
        auth: AdminAuthContext,
        Parameters(request): Parameters<CreateGameRequest>,
    ) -> Result<String, String> {
        self.require_admin(&auth)?;
        let message_timeout = match request.message_timeout_ms {
            Some(milliseconds) => Some(Duration::milliseconds(
                i64::try_from(milliseconds).map_err(|error| format!("message_timeout_ms too large: {error}"))?,
            )),
            None => None,
        };
        let action_timeout = match request.action_timeout_ms {
            Some(milliseconds) => Some(Duration::milliseconds(
                i64::try_from(milliseconds).map_err(|error| format!("action_timeout_ms too large: {error}"))?,
            )),
            None => None,
        };
        let table_talk = match request.table_talk {
            Some(TableTalkModeRequest::Off) => TableTalkMode::Off,
            Some(TableTalkModeRequest::TurnStart) => TableTalkMode::TurnStart,
            Some(TableTalkModeRequest::RoundBoundary) => TableTalkMode::RoundBoundary,
            Some(TableTalkModeRequest::SignificantEvent) => TableTalkMode::SignificantEvent,
            None => TableTalkMode::RoundBoundary,
        };
        let setup = agent_knights_core::GameSetup {
            decks: request.decks,
            deck_names: request.deck_names,
            player_names: request.player_names,
            base_seed: request.base_seed,
            max_turns: request.max_turns,
            message_timeout,
            action_timeout,
            greetings: request.greetings,
            silent_seats: request.silent_seats,
            table_talk: Some(table_talk),
            priority_prompt_policy: None,
            simulator_revision: None,
            deck_sources: None,
            simulator_revision_segments: None,
            lazy_priority_seats: request.lazy_priority_seats,
        };
        let status = self.games.start_create_game(setup).await.map_err(|error| error.to_string())?;
        to_toon(&CreateStatusResponse::from(&status))
    }

    #[tool(
        description = "Report progress of a game creation job started by create_game; once state is ready the response includes metadata plus seat tokens, short seat_handles, spectator token, and admin token"
    )]
    pub async fn get_create_status(
        &self,
        auth: AdminAuthContext,
        Parameters(request): Parameters<ResumeGameRequest>,
    ) -> Result<String, String> {
        self.require_admin(&auth)?;
        let game_id = parse_game_id(&request.game_id)?;
        let status = self.games.create_status(game_id).await.map_err(|error| error.to_string())?;
        to_toon(&CreateStatusResponse::from(&status))
    }

    #[tool(description = "List games with status and metadata")]
    pub async fn list_games(&self, Parameters(request): Parameters<ListGamesRequest>) -> Result<String, String> {
        let page = CoreListGamesRequest::new(request.offset.unwrap_or(0), page_limit(request.limit))
            .map_err(|error| error.to_string())?;
        let page = self.games.games(page).await.map_err(|error| error.to_string())?;
        to_toon(&GameListPageDto::from(&page))
    }

    #[tool(description = "Read a game's public metadata and status, including sanitized creation setup when persisted")]
    pub async fn get_game(&self, Parameters(request): Parameters<GetGameRequest>) -> Result<String, String> {
        let game_id = self.resolve_game_id(request.game_id)?;
        let metadata = self.games.game_metadata(game_id).await.map_err(|error| error.to_string())?;
        let setup = self
            .games
            .game_setup(game_id)
            .await
            .map_err(|error| error.to_string())?
            .as_ref()
            .map(GameSetupSummaryDto::from);
        to_toon(&GameDetailDto {
            metadata: GameMetadataDto::from(&metadata),
            setup,
        })
    }

    #[tool(
        description = "Export a game's metadata, sanitized creation setup, and committed action log for archival; requires admin auth. Works for finished games."
    )]
    pub async fn export_game(
        &self,
        auth: AdminAuthContext,
        Parameters(request): Parameters<GetGameRequest>,
    ) -> Result<String, String> {
        self.require_admin(&auth)?;
        let game_id = self.resolve_game_id(request.game_id)?;
        let metadata = self.games.game_metadata(game_id).await.map_err(|error| error.to_string())?;
        let setup = self
            .games
            .game_setup(game_id)
            .await
            .map_err(|error| error.to_string())?
            .as_ref()
            .map(GameSetupSummaryDto::from);
        let actions = self.games.game_actions(game_id).await.map_err(|error| error.to_string())?;
        to_toon(&GameArchiveDto {
            metadata: GameMetadataDto::from(&metadata),
            setup,
            actions: actions.iter().map(CommittedGameActionDto::from).collect(),
        })
    }

    #[tool(
        description = "Start resuming a persisted running game in the background from its setup and action log; returns progress immediately and, once state is ready, metadata plus fresh seat tokens, short seat_handles, spectator token, and admin token. Poll with get_resume_status."
    )]
    pub async fn resume_game(
        &self,
        auth: AdminAuthContext,
        Parameters(request): Parameters<ResumeGameRequest>,
    ) -> Result<String, String> {
        self.require_admin(&auth)?;
        let game_id = parse_game_id(&request.game_id)?;
        let status = self.games.resume_game(game_id).await.map_err(|error| error.to_string())?;
        to_toon(&ResumeStatusResponse::from(&status))
    }

    #[tool(
        description = "Report progress of a resumed or live game; once state is ready the response includes metadata plus fresh seat tokens, short seat_handles, spectator token, and admin token"
    )]
    pub async fn get_resume_status(
        &self,
        auth: AdminAuthContext,
        Parameters(request): Parameters<ResumeGameRequest>,
    ) -> Result<String, String> {
        self.require_admin(&auth)?;
        let game_id = parse_game_id(&request.game_id)?;
        let status = self.games.resume_status(game_id).await.map_err(|error| error.to_string())?;
        to_toon(&ResumeStatusResponse::from(&status))
    }

    #[tool(
        description = "Read game state filtered by the supplied token: public without a token, seat-specific with a seat token, or full with spectator/admin tokens"
    )]
    pub async fn get_game_state(&self, Parameters(request): Parameters<GetGameStateRequest>) -> Result<String, String> {
        let (game, token) = self.resolve_viewer_game(request.game_id, request.token)?;
        let viewer = game.viewer(token.as_ref()).map_err(|error| error.to_string())?;
        let state = viewer.state().map_err(|error| error.to_string())?;
        to_toon(&GameStateViewDto::from(&state))
    }

    #[tool(description = "Read a page of game history filtered by the supplied token's role")]
    pub async fn get_game_history(&self, Parameters(request): Parameters<GetGameHistoryRequest>) -> Result<String, String> {
        let (game, token) = self.resolve_viewer_game(request.game_id, request.token)?;
        let viewer = game.viewer(token.as_ref()).map_err(|error| error.to_string())?;
        let page =
            HistoryPageRequest::new(request.offset.unwrap_or(0), page_limit(request.limit)).map_err(|error| error.to_string())?;
        let history = viewer.history(page).await.map_err(|error| error.to_string())?;
        to_toon(&HistoryPageDto::from(&history))
    }

    #[tool(description = "Read a page of the public game message board and any active message priority round")]
    pub async fn get_game_messages(&self, Parameters(request): Parameters<GetGameMessagesRequest>) -> Result<String, String> {
        let (game, token) = self.resolve_viewer_game(request.game_id, request.token)?;
        let viewer = game.viewer(token.as_ref()).map_err(|error| error.to_string())?;
        let page = MessagePageRequest::new(request.after.map(MessageId::from_raw), page_limit(request.limit))
            .map_err(|error| error.to_string())?;
        let messages = viewer.messages(page).map_err(|error| error.to_string())?;
        to_toon(&MessagePageDto::from(&messages))
    }

    #[tool(
        description = "Read this seat's pending game action (with submission_template/next_step/significant), waiting state, or terminal result. seat_token accepts a full seat JWT or the short ak1. seat_handle; game_id is optional with a handle."
    )]
    pub async fn get_game_actions(&self, Parameters(request): Parameters<GetGameActionsRequest>) -> Result<String, String> {
        let (_, game, seat) = self.resolve_seat(request.game_id, request.seat_token)?;
        let actions = seat.get_game_actions().map_err(|error| error.to_string())?;
        let recent = match &actions {
            GameActionsView::MessagePending(round) => recent_message_context(&game, round),
            GameActionsView::Pending(_) | GameActionsView::Waiting | GameActionsView::Terminal { .. } => Vec::new(),
        };
        to_toon(&GameActionsViewDto::from_view_with_messages(&actions, &recent))
    }

    #[tool(description = "Record a private thought in the seat journal; tokens are rejected")]
    pub async fn record_thought(&self, Parameters(request): Parameters<RecordThoughtRequest>) -> Result<String, String> {
        let token = self.resolve_seat_token(request.seat_token)?;
        self.ensure_no_token_leak(&request.text, &[token.as_str()])?;
        let journal = self.thoughts.journal(&token).map_err(|error| error.to_string())?;
        let thought = journal.record(request.text).await.map_err(|error| error.to_string())?;
        to_toon(&ThoughtDto::from(&thought))
    }

    #[tool(description = "Read a page of the seat journal")]
    pub async fn get_thoughts(&self, Parameters(request): Parameters<GetThoughtsRequest>) -> Result<String, String> {
        let token = self.resolve_seat_token(request.seat_token)?;
        let journal = self.thoughts.journal(&token).map_err(|error| error.to_string())?;
        let page = ThoughtPageRequest::new(request.after.map(ThoughtId::from_raw), page_limit(request.limit))
            .map_err(|error| error.to_string())?;
        let thoughts = journal.entries(page).await.map_err(|error| error.to_string())?;
        to_toon(&ThoughtPageDto::from(&thoughts))
    }

    #[tool(description = "Post a message to the game's public message board when this seat may post; tokens are rejected")]
    pub async fn send_game_message(&self, Parameters(request): Parameters<SendGameMessageRequest>) -> Result<String, String> {
        let (token, _, seat) = self.resolve_seat(request.game_id, request.seat_token)?;
        self.ensure_no_token_leak(&request.text, &[token.as_str()])?;
        let message = seat.send_message(request.text).await.map_err(|error| error.to_string())?;
        to_toon(&GameMessageDto::from(&message))
    }

    #[tool(description = "Pass this seat's message priority turn, if it holds the active message prompt")]
    pub async fn pass_game_message_priority(
        &self,
        Parameters(request): Parameters<PassGameMessagePriorityRequest>,
    ) -> Result<String, String> {
        let (_, _, seat) = self.resolve_seat(request.game_id, request.seat_token)?;
        let round: Option<MessageRoundView> = seat.pass_message_priority().await.map_err(|error| error.to_string())?;
        to_toon(&PassMessagePriorityResponse::from(round))
    }

    #[tool(
        description = "Long-poll this seat's update stream, bounded by timeout_ms; pending actions arrive in events with submission_template/next_step/significant and a seat_state snapshot. A timeout returns an empty event list with the cursor unchanged."
    )]
    pub async fn get_game_updates(&self, Parameters(request): Parameters<GetGameUpdatesRequest>) -> Result<String, String> {
        let (_, game, seat) = self.resolve_seat(request.game_id, request.seat_token)?;
        let after = request.cursor.map(UpdateCursor::from_raw);
        let timeout = std::time::Duration::from_millis(request.timeout_ms.unwrap_or(DEFAULT_UPDATES_TIMEOUT_MS));
        let mut stream = seat.subscribe_updates(after).map_err(|error| error.to_string())?;
        let batch = match tokio::time::timeout(timeout, stream.next()).await {
            Ok(Some(batch)) => batch,
            Ok(None) => empty_update_batch(&game, after)?,
            Err(_) => empty_update_batch(&game, after)?,
        };
        let has_pending = batch.events.iter().any(|event| match event {
            agent_knights_core::UpdateEvent::GameActionPending(_) => true,
            agent_knights_core::UpdateEvent::MessagePriority(_) => true,
            agent_knights_core::UpdateEvent::MessagePosted(_)
            | agent_knights_core::UpdateEvent::MessagePriorityExpired { .. }
            | agent_knights_core::UpdateEvent::MessageRoundClosed { .. }
            | agent_knights_core::UpdateEvent::GameFinished { .. } => false,
        });
        let seat_state = if has_pending {
            match seat.state().map_err(|error| error.to_string())? {
                GameStateView::Seat(state) => Some(state),
                GameStateView::Public(_) | GameStateView::Full(_) => None,
            }
        } else {
            None
        };
        let recent = batch
            .events
            .iter()
            .find_map(|event| match event {
                UpdateEvent::MessagePriority(round) => Some(recent_message_context(&game, round)),
                _ => None,
            })
            .unwrap_or_default();
        to_toon(&UpdateBatchDto::from_batch_with_messages(
            &batch,
            seat_state.as_ref(),
            &recent,
        ))
    }

    #[tool(description = SUBMIT_GAME_ACTION_DESCRIPTION)]
    pub async fn submit_game_action(&self, Parameters(request): Parameters<SubmitGameActionRequest>) -> Result<String, String> {
        let (token, _, seat) = self.resolve_seat(request.game_id, request.seat_token)?;
        let action_id = parse_action_id(&request.action_id)?;
        let payload = request.action.into_core();
        let pending = match seat.get_game_actions().map_err(|error| error.to_string())? {
            GameActionsView::Pending(action) => Some(action),
            GameActionsView::MessagePending(_) | GameActionsView::Waiting | GameActionsView::Terminal { .. } => None,
        };
        let thought = request
            .thought
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        let journal_thought = if let Some(pending) = pending.as_ref().filter(|action| action.action_id == action_id) {
            pending.parse_submission(payload.clone()).map_err(|error| error.to_string())?;
            let significant = pending.submission_is_significant(&payload);
            if significant && thought.is_none() {
                return Err("thought is required for this significant game action".to_owned());
            }
            // Routine passes, mana steps, and mechanical cost steps stay out of
            // the journal even when a chatty model narrates them.
            if significant {
                if let Some(thought) = &thought {
                    self.ensure_no_token_leak(thought, &[token.as_str()])?;
                    Some(thought.clone())
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        let outcome = match seat.submit_game_action(action_id, payload).await {
            Ok(outcome) => outcome,
            Err(GameError::Core(CoreError::ActionRejected(rejection))) => {
                let retry = match seat.get_game_actions() {
                    Ok(GameActionsView::Pending(action)) => to_toon(&PendingGameActionDto::from(&action))
                        .unwrap_or_else(|_| "call get_game_actions to see the unchanged pending action".to_owned()),
                    _ => "call get_game_actions to see the unchanged pending action".to_owned(),
                };
                return Err(format!(
                    "{rejection}; the pending action remains open. Submit a corrected action against: {retry}"
                ));
            }
            Err(error) => return Err(error.to_string()),
        };
        if let Some(thought) = journal_thought {
            let journal = self.thoughts.journal(&token).map_err(|error| error.to_string())?;
            journal.record(thought).await.map_err(|error| error.to_string())?;
        }
        let view = seat.state().map_err(|error| error.to_string())?;
        to_toon(&SubmitGameActionResponse {
            outcome: SubmissionOutcomeDto::from(&outcome),
            view: GameStateViewDto::from(&view),
        })
    }
}

impl AgentKnightsMcpServer {
    /// Build the rmcp Streamable HTTP service; its session factory clones this
    /// server so every session shares the same game/thought handles.
    pub fn streamable_http(&self, config: StreamableHttpServerConfig) -> StreamableHttpService<Self, LocalSessionManager> {
        let server = self.clone();
        StreamableHttpService::new(move || Ok(server.clone()), Arc::new(LocalSessionManager::default()), config)
    }
}

#[prompt_router]
impl AgentKnightsMcpServer {
    #[prompt(
        name = "seat-agent",
        description = "Example per-seat agent prompt; the agent passes game_id and seat_token explicitly"
    )]
    async fn seat_agent_prompt(&self, Parameters(args): Parameters<SeatAgentPromptArgs>) -> Vec<PromptMessage> {
        vec![PromptMessage::new_text(Role::User, render_seat_prompt(&args))]
    }
}

#[tool_handler]
#[prompt_handler(router = self.prompt_router)]
impl ServerHandler for AgentKnightsMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_prompts().build())
            .with_server_info(Implementation::new("agent-knights", "0.1.0"))
            .with_instructions(SERVER_INSTRUCTIONS.to_string())
    }
}
