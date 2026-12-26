use std::{str::FromStr, sync::Arc};

use agent_knights_agent_tools::AgentTools;
use agent_knights_core::{GameId, ListGamesRequest as CoreListGamesRequest};
use agent_knights_game::GameService;
use agent_knights_thoughts::ThoughtService;
use agent_knights_wire::resolve_page_limit;
use rmcp::{
    ServerHandler,
    handler::server::{router::prompt::PromptRouter, wrapper::Parameters},
    model::{Implementation, PromptMessage, Role, ServerCapabilities, ServerConfig},
    prompt, prompt_handler, prompt_router, tool, tool_handler, tool_router,
    transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{auth::AdminAuthContext, dto::*, error::ToolError};

const SERVER_INSTRUCTIONS: &str = include_str!("../prompts/server-instructions.md");
const SUBMIT_GAME_ACTION_DESCRIPTION: &str = include_str!("../prompts/submit-game-action.md");
const SEAT_AGENT_PROMPT: &str = include_str!("../prompts/seat-agent-prompt.md");

#[derive(Clone)]
pub struct AgentKnightsMcpServer {
    games: GameService,
    tools: AgentTools,
    admin_api_key: Option<Arc<str>>,
    /// Only the in-process/stdio server instance created by `new` may treat a
    /// missing request context as trusted local. HTTP services turn this off.
    trust_local_missing_context: bool,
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

fn to_toon<T: Serialize>(value: &T) -> Result<String, ToolError> {
    match RESULT_FORMAT.get().copied().unwrap_or_default() {
        ResultFormat::Toon => {
            toon_format::encode_default(value).map_err(|error| ToolError::Encode(format!("encode TOON response: {error}")))
        }
        ResultFormat::Json => {
            serde_json::to_string(value).map_err(|error| ToolError::Encode(format!("encode JSON response: {error}")))
        }
    }
}

fn parse_game_id(raw: &str) -> Result<GameId, ToolError> {
    GameId::from_str(raw).map_err(|error| ToolError::invalid(format!("invalid game_id: {error}")))
}

/// Single-pass placeholder substitution: user text containing another
/// placeholder token is inserted verbatim and never expanded again.
fn render_seat_prompt(args: &SeatAgentPromptArgs) -> String {
    interpolate_template(
        SEAT_AGENT_PROMPT,
        &[
            ("{{SEAT}}", args.seat.as_deref()),
            ("{{PLAYER_NAME}}", args.player_name.as_deref()),
            ("{{COLOR}}", args.color.as_deref()),
            ("{{DECK_NAME}}", args.deck_name.as_deref()),
        ],
    )
}

fn interpolate_template(template: &str, replacements: &[(&str, Option<&str>)]) -> String {
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(index) = rest.find("{{") {
        rendered.push_str(&rest[..index]);
        let after = &rest[index..];
        if let Some((token, value)) = replacements.iter().find(|(token, _)| after.starts_with(token)) {
            match value {
                Some(value) => rendered.push_str(value),
                None => rendered.push_str(token),
            }
            rest = &after[token.len()..];
        } else {
            rendered.push_str("{{");
            rest = &after[2..];
        }
    }
    rendered.push_str(rest);
    rendered
}

#[tool_router]
impl AgentKnightsMcpServer {
    pub fn new(games: GameService, thoughts: ThoughtService) -> Self {
        let tools = AgentTools::new(games.clone(), thoughts);
        Self {
            games,
            tools,
            admin_api_key: None,
            trust_local_missing_context: true,
            prompt_router: Self::prompt_router(),
        }
    }

    pub fn with_admin_api_key(mut self, admin_api_key: impl Into<Arc<str>>) -> Self {
        self.admin_api_key = Some(admin_api_key.into());
        self.trust_local_missing_context = false;
        self
    }

    /// Attach the optional TTS narrator that pre-caches table-talk clips when
    /// a seat submits a message.
    pub fn with_message_narrator(mut self, narrator: Option<Arc<dyn agent_knights_core::MessageNarrator>>) -> Self {
        self.tools = self.tools.with_message_narrator(narrator);
        self
    }

    fn http_mode(&self) -> Self {
        let mut server = self.clone();
        server.trust_local_missing_context = false;
        server
    }

    fn require_admin(&self, auth: &AdminAuthContext) -> Result<(), ToolError> {
        if self.trust_local_missing_context && auth.is_missing() {
            return Ok(());
        }
        auth.verify(self.admin_api_key.as_deref()).map_err(ToolError::from)
    }

    fn resolve_game_id(&self, game_id: String) -> Result<GameId, ToolError> { parse_game_id(&game_id) }

    #[tool(
        description = "Start creating a live Commander game in the background from deck inputs; returns game_id and progress immediately. Poll get_create_status until state is ready for game metadata plus one seat token and one short seat_handle (ak1.…/ak2.…) per seat, a spectator token, and an admin token. Prefer seat_handles in agent prompts and pass one as seat_token; game_id is optional when using a handle. Optional table_talk (off|turn_start|round_boundary|significant_event) controls server-opened message windows; defaults to round_boundary. Optional message_timeout_ms defaults to 60000; optional action_timeout_ms defaults to 120000 (0 disables the pending-action timer). Optional seat_agents (one per seat: {kind: external|integrated, startup_prompt?}) selects external clients vs. server-run integrated seats; startup prompts are capped at 2000 characters."
    )]
    pub async fn create_game(
        &self,
        auth: AdminAuthContext,
        Parameters(request): Parameters<CreateGameRequest>,
    ) -> Result<String, ToolError> {
        self.require_admin(&auth)?;
        let setup = request.into_setup()?;
        let status = self.games.start_create_game(setup).await?;
        to_toon(&CreateStatusResponse::with_core_tokens(&status))
    }

    #[tool(
        description = "Report progress of a game creation job started by create_game; once state is ready the response includes metadata plus seat tokens, short seat_handles, spectator token, and admin token"
    )]
    pub async fn get_create_status(
        &self,
        auth: AdminAuthContext,
        Parameters(request): Parameters<GetCreateStatusRequest>,
    ) -> Result<String, ToolError> {
        self.require_admin(&auth)?;
        let game_id = parse_game_id(&request.game_id)?;
        let status = self.games.create_status(game_id).await?;
        to_toon(&CreateStatusResponse::with_core_tokens(&status))
    }

    #[tool(description = "List games with status and metadata")]
    pub async fn list_games(&self, Parameters(request): Parameters<ListGamesRequest>) -> Result<String, ToolError> {
        let page = CoreListGamesRequest::new(request.offset.unwrap_or(0), resolve_page_limit(request.limit)?)?;
        let page = self.games.games(page).await?;
        let response: GameListPageDto<GameMetadataDto> = GameListPageDto::from(&page);
        to_toon(&response)
    }

    #[tool(description = "Read a game's public metadata and status, including sanitized creation setup when persisted")]
    pub async fn get_game(&self, Parameters(request): Parameters<GetGameRequest>) -> Result<String, ToolError> {
        let game_id = self.resolve_game_id(request.game_id)?;
        let metadata = self.games.game_metadata(game_id).await?;
        let setup = self.games.game_setup(game_id).await?.as_ref().map(GameSetupSummaryDto::from);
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
        Parameters(request): Parameters<ExportGameRequest>,
    ) -> Result<String, ToolError> {
        self.require_admin(&auth)?;
        let game_id = self.resolve_game_id(request.game_id)?;
        let metadata = self.games.game_metadata(game_id).await?;
        let setup = self.games.game_setup(game_id).await?.as_ref().map(GameSetupSummaryDto::from);
        let actions = self.games.game_actions(game_id).await?;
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
    ) -> Result<String, ToolError> {
        self.require_admin(&auth)?;
        let game_id = parse_game_id(&request.game_id)?;
        let status = self.games.resume_game(game_id).await?;
        to_toon(&ResumeStatusResponse::from(&status))
    }

    #[tool(
        description = "Report progress of a resumed or live game; once state is ready the response includes metadata plus fresh seat tokens, short seat_handles, spectator token, and admin token"
    )]
    pub async fn get_resume_status(
        &self,
        auth: AdminAuthContext,
        Parameters(request): Parameters<GetResumeStatusRequest>,
    ) -> Result<String, ToolError> {
        self.require_admin(&auth)?;
        let game_id = parse_game_id(&request.game_id)?;
        let status = self.games.resume_status(game_id).await?;
        to_toon(&ResumeStatusResponse::from(&status))
    }

    #[tool(
        description = "Read game state filtered by the supplied token: public without a token, seat-specific with a seat token, or full with spectator/admin tokens"
    )]
    pub async fn get_game_state(&self, Parameters(request): Parameters<GetGameStateRequest>) -> Result<String, ToolError> {
        let response = self.tools.get_game_state(request).await?;
        to_toon(&response)
    }

    #[tool(description = "Read a page of game history filtered by the supplied token's role")]
    pub async fn get_game_history(&self, Parameters(request): Parameters<GetGameHistoryRequest>) -> Result<String, ToolError> {
        let response = self.tools.get_game_history(request).await?;
        to_toon(&response)
    }

    #[tool(description = "Read a page of the public game message board and any active message priority round")]
    pub async fn get_game_messages(&self, Parameters(request): Parameters<GetGameMessagesRequest>) -> Result<String, ToolError> {
        let response = self.tools.get_game_messages(request).await?;
        to_toon(&response)
    }

    #[tool(
        description = "Search the server's local Scryfall oracle card data (the same cards.json the engine uses) for oracle text, card identity, and card lookup. Read-only and public: no seat token or game_id required. Provide at least one filter: query (contains match across name, oracle text, and type line), name, oracle_text, type_line (case-insensitive contains), colors and color_identity (cards whose colors are within these letters: W, U, B, R, G; colorless counts as within any list), mana_value_min and mana_value_max (inclusive), and format (Scryfall legality key such as commander). Paginated: limit defaults to 20 and is capped at 50; use offset and next_offset to page. Results omit image URIs."
    )]
    pub async fn search_cards(&self, Parameters(request): Parameters<SearchCardsRequest>) -> Result<String, ToolError> {
        let response = self.tools.search_cards(request).await?;
        to_toon(&response)
    }

    #[tool(
        description = "Read this seat's pending game action (with submission_template/next_step/significant), waiting/eliminated state, or terminal result. seat_token accepts a full seat JWT or the short seat_handle (ak1./ak2.); game_id is optional with a handle."
    )]
    pub async fn get_game_actions(&self, Parameters(request): Parameters<GetGameActionsRequest>) -> Result<String, ToolError> {
        let response = self.tools.get_game_actions(request).await?;
        to_toon(&response)
    }

    #[tool(description = "Record a private thought in the seat journal; tokens are rejected")]
    pub async fn record_thought(&self, Parameters(request): Parameters<RecordThoughtRequest>) -> Result<String, ToolError> {
        let response = self.tools.record_thought(request).await?;
        to_toon(&response)
    }

    #[tool(description = "Read a page of the seat journal")]
    pub async fn get_thoughts(&self, Parameters(request): Parameters<GetThoughtsRequest>) -> Result<String, ToolError> {
        let response = self.tools.get_thoughts(request).await?;
        to_toon(&response)
    }

    #[tool(description = "Post a message to the game's public message board when this seat may post; tokens are rejected")]
    pub async fn send_game_message(&self, Parameters(request): Parameters<SendGameMessageRequest>) -> Result<String, ToolError> {
        let response = self.tools.send_game_message(request).await?;
        to_toon(&response)
    }

    #[tool(description = "Pass this seat's message priority turn, if it holds the active message prompt")]
    pub async fn pass_game_message_priority(
        &self,
        Parameters(request): Parameters<PassGameMessagePriorityRequest>,
    ) -> Result<String, ToolError> {
        let response = self.tools.pass_game_message_priority(request).await?;
        to_toon(&response)
    }

    #[tool(
        description = "Long-poll this seat's update stream, bounded by timeout_ms (default 30000, max 120000); pending actions arrive in events with submission_template/next_step/significant and a seat_state snapshot. A timeout returns an empty event list with the cursor unchanged."
    )]
    pub async fn get_game_updates(&self, Parameters(request): Parameters<GetGameUpdatesRequest>) -> Result<String, ToolError> {
        let response = self.tools.get_game_updates(request).await?;
        to_toon(&response)
    }

    #[tool(description = SUBMIT_GAME_ACTION_DESCRIPTION)]
    pub async fn submit_game_action(
        &self,
        Parameters(request): Parameters<SubmitGameActionRequest>,
    ) -> Result<String, ToolError> {
        let response = self.tools.submit_game_action(request).await?;
        to_toon(&response)
    }
}

impl AgentKnightsMcpServer {
    /// Build the rmcp Streamable HTTP service; its session factory clones this
    /// server so every session shares the same game/thought handles.
    pub fn streamable_http(&self, config: StreamableHttpServerConfig) -> StreamableHttpService<Self, LocalSessionManager> {
        let server = self.http_mode();
        // rmcp reaps an idle MCP session after 5 minutes, which kills the next
        // tool call from a seat agent that thought too long between calls. We
        // keep no per-session state (seat tokens scope every call), so idle an hour.
        let mut sessions = LocalSessionManager::default();
        sessions.session_config.keep_alive = Some(std::time::Duration::from_secs(3600));
        StreamableHttpService::new(move || Ok(server.clone()), Arc::new(sessions), config)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::AdminAuthError;

    fn args(seat: Option<&str>) -> SeatAgentPromptArgs {
        SeatAgentPromptArgs {
            seat: seat.map(str::to_owned),
            player_name: Some("Alice".to_owned()),
            color: Some("red".to_owned()),
            deck_name: Some("Aggro".to_owned()),
        }
    }

    #[test]
    fn prompt_interpolation_is_single_pass() {
        let rendered = render_seat_prompt(&args(Some("{{PLAYER_NAME}}")));
        assert!(rendered.contains("{{PLAYER_NAME}}"), "user placeholder must not expand");
        assert!(rendered.contains("Alice"), "real player name still inserted");
        assert!(!rendered.contains("{{SEAT}}"), "known placeholder replaced once");
    }

    #[test]
    fn http_mode_defaults_to_deny_missing_context() {
        let listener = || {
            let catalog = Arc::new(agent_knights_mtg::CardCatalog::new("unused"));
            let signer = agent_knights_core::TokenSigner::new(agent_knights_core::TokenConfig::ephemeral());
            let driver: Arc<dyn agent_knights_mtg::EngineDriver> = Arc::new(agent_knights_mtg::FakeEngineDriver::new(Vec::new()));
            let games = agent_knights_game::GameService::new(agent_knights_game::GameServiceConfig {
                token_signer: signer.clone(),
                catalog,
                importer: agent_knights_mtg::DeckImporter::new("test").unwrap(),
                engine_driver: driver,
                timeline: Arc::new(agent_knights_core::InMemoryGameTimeline::new()),
                game_store: None,
                message_store: None,
                default_max_turns: 10,
                default_message_timeout: chrono::Duration::seconds(10),
                default_action_timeout: chrono::Duration::seconds(10),
            });
            let thoughts = agent_knights_thoughts::ThoughtService::new(agent_knights_thoughts::ThoughtServiceConfig {
                token_signer: signer,
                timeline: Arc::new(agent_knights_core::InMemoryGameTimeline::new()),
                thought_store: None,
            });
            (games, thoughts)
        };
        let (games, thoughts) = listener();
        let stdio = AgentKnightsMcpServer::new(games, thoughts);
        assert!(stdio.require_admin(&AdminAuthContext::missing()).is_ok());
        let http = stdio.with_admin_api_key("key");
        assert_eq!(
            http.require_admin(&AdminAuthContext::missing()).unwrap_err().to_string(),
            AdminAuthError::MissingOrInvalid.to_string()
        );
        assert!(
            http.require_admin(&AdminAuthContext::http(Some("bearer key".to_owned())))
                .is_ok()
        );
        assert!(
            http.require_admin(&AdminAuthContext::http(Some("bearer wrong".to_owned())))
                .is_err()
        );
    }
}
