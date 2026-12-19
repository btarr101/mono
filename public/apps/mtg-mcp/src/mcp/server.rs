use std::sync::Arc;

use rmcp::{ServerHandler, handler::server::wrapper::Parameters, schemars, tool, tool_handler, tool_router};
use serde::Deserialize;
use serde_json::Value;

use crate::core::{
    app::{AppState, CreateGameRequest, SimulationRequest},
    interactive::SeatController,
    simulation::{DEFAULT_GAMES, DEFAULT_MAX_TURNS, DEFAULT_SEED},
};

#[derive(Clone)]
pub struct MtgMcpServer {
    state: Arc<AppState>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ValidateDeckRequest {
    /// Raw MTGO/Arena-style decklist text, a file path, or a Moxfield/Archidekt deck URL.
    deck: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct RunSimulationRequest {
    /// 2 to 4 deck inputs in seat order. Each is raw decklist text, a file path, or a Moxfield/Archidekt URL.
    decks: Vec<String>,
    /// Optional display names matching decks length.
    deck_names: Option<Vec<String>>,
    /// Number of games to play. Defaults to 1.
    games: Option<u32>,
    /// Base seed; each game derives a deterministic seed from this.
    base_seed: Option<u64>,
    /// Maximum turns per game before the game is recorded as aborted.
    max_turns: Option<u32>,
    /// Optional player names matching decks length.
    player_names: Option<Vec<String>>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct GetSimulationRequest {
    simulation_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct GetDiagnosticsLogRequest {
    /// Number of trailing log lines to return. Defaults to 200, clamped to 2000.
    lines: Option<usize>,
    /// Optional substring filter, such as a simulation ID.
    contains: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct GetGameLogRequest {
    game_id: String,
    /// Event offset for pagination.
    offset: Option<usize>,
    /// Maximum events to return, clamped to 1000.
    limit: Option<usize>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct CreateGameRequestParams {
    /// 2 to 4 deck inputs in seat order. Each is raw decklist text, a file path, or a Moxfield/Archidekt URL.
    decks: Vec<String>,
    /// Optional display names matching decks length.
    deck_names: Option<Vec<String>>,
    /// Optional player names matching decks length.
    player_names: Option<Vec<String>>,
    /// Optional controllers matching decks length: "human" or "policy". Defaults to seat 0 human and the rest policy.
    controllers: Option<Vec<String>>,
    /// Optional seed for the engine RNG.
    base_seed: Option<u64>,
    /// Maximum turns before the game is recorded as aborted.
    max_turns: Option<u32>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ListGamesRequest {}

#[derive(Deserialize, schemars::JsonSchema)]
struct GameIdRequest {
    game_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ResumeJobRequest {
    /// Resume job ID returned by resume_game.
    job_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct GetGameViewRequest {
    game_id: String,
    /// Seat whose private view and hand should be shown.
    seat: usize,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct GetLegalActionsRequest {
    game_id: String,
    /// Seat whose pending decision should be returned.
    seat: usize,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct TakeActionRequest {
    game_id: String,
    /// The request_id from the current game update.
    request_id: String,
    /// Index from the pending priority actions list returned by get_legal_actions.
    action_index: usize,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct PassPriorityRequest {
    game_id: String,
    /// The request_id from the current game update.
    request_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct SubmitDecisionRequest {
    game_id: String,
    /// The request_id from the current game update.
    request_id: String,
    /// Decision-shaped response described by get_legal_actions for this pending request.
    response: Value,
}

#[tool_router]
impl MtgMcpServer {
    pub fn new(state: Arc<AppState>) -> Self { Self { state } }

    #[tool(description = "Validate a Commander decklist, deck file, or Moxfield/Archidekt URL")]
    async fn validate_deck(&self, Parameters(request): Parameters<ValidateDeckRequest>) -> Result<String, String> {
        let validation = self
            .state
            .validate_deck(&request.deck)
            .await
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&validation).map_err(|error| error.to_string())
    }

    #[tool(description = "Start a 2-4 player Commander simulation from deck inputs and return its state ID")]
    async fn run_simulation(&self, Parameters(request): Parameters<RunSimulationRequest>) -> Result<String, String> {
        let view = self
            .state
            .start_simulation(SimulationRequest {
                decks: request.decks,
                deck_names: request.deck_names,
                games: request.games.unwrap_or(DEFAULT_GAMES),
                base_seed: request.base_seed.unwrap_or(DEFAULT_SEED),
                max_turns: request.max_turns.unwrap_or(DEFAULT_MAX_TURNS),
                player_names: request.player_names,
            })
            .await
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&view).map_err(|error| error.to_string())
    }

    #[tool(description = "Read simulation progress, aggregate summary, and game IDs")]
    async fn get_simulation(&self, Parameters(request): Parameters<GetSimulationRequest>) -> Result<String, String> {
        let view = self
            .state
            .get_simulation(&request.simulation_id)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("simulation not found: {}", request.simulation_id))?;
        serde_json::to_string(&view).map_err(|error| error.to_string())
    }

    #[tool(description = "Create a live interactive Commander game and advance to the first human decision")]
    async fn create_game(&self, Parameters(request): Parameters<CreateGameRequestParams>) -> Result<String, String> {
        let controllers = match request.controllers {
            Some(values) => Some(
                values
                    .iter()
                    .map(|value| value.parse::<SeatController>().map_err(|error| error.to_string()))
                    .collect::<Result<Vec<_>, String>>()?,
            ),
            None => None,
        };
        let view = self
            .state
            .create_game(CreateGameRequest {
                decks: request.decks,
                deck_names: request.deck_names,
                player_names: request.player_names,
                controllers,
                base_seed: request.base_seed.unwrap_or(DEFAULT_SEED),
                max_turns: request.max_turns.unwrap_or(DEFAULT_MAX_TURNS),
            })
            .await
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&view).map_err(|error| error.to_string())
    }

    #[tool(description = "List interactive games with status and pending decision summaries")]
    fn list_games(&self, Parameters(_request): Parameters<ListGamesRequest>) -> Result<String, String> {
        serde_json::to_string(&self.state.list_games()).map_err(|error| error.to_string())
    }

    #[tool(description = "Read interactive game status, metadata, pending decision, and outcome")]
    fn get_game(&self, Parameters(request): Parameters<GameIdRequest>) -> Result<String, String> {
        let view = self.state.get_game(&request.game_id).map_err(|error| error.to_string())?;
        serde_json::to_string(&view).map_err(|error| error.to_string())
    }

    #[tool(description = "Read a seat-specific interactive game view with hidden information removed")]
    fn get_game_view(&self, Parameters(request): Parameters<GetGameViewRequest>) -> Result<String, String> {
        let view = self
            .state
            .get_game_view(&request.game_id, request.seat)
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&view).map_err(|error| error.to_string())
    }

    #[tool(description = "Return the pending decision, legal actions, and response shape for a seat")]
    fn get_legal_actions(&self, Parameters(request): Parameters<GetLegalActionsRequest>) -> Result<String, String> {
        let pending = self
            .state
            .get_legal_actions(&request.game_id, request.seat)
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&pending).map_err(|error| error.to_string())
    }

    #[tool(description = "Take a specific legal priority action by index and advance to the next decision")]
    async fn take_action(&self, Parameters(request): Parameters<TakeActionRequest>) -> Result<String, String> {
        let view = self
            .state
            .take_action(&request.game_id, &request.request_id, request.action_index)
            .await
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&view).map_err(|error| error.to_string())
    }

    #[tool(description = "Pass priority for the pending priority decision and advance to the next decision")]
    async fn pass_priority(&self, Parameters(request): Parameters<PassPriorityRequest>) -> Result<String, String> {
        let view = self
            .state
            .pass_priority(&request.game_id, &request.request_id)
            .await
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&view).map_err(|error| error.to_string())
    }

    #[tool(
        description = "Submit a typed response to the current non-priority decision (targets, objects, options, attackers, blockers, distribution, mana payment, etc.)"
    )]
    async fn submit_decision(&self, Parameters(request): Parameters<SubmitDecisionRequest>) -> Result<String, String> {
        let view = self
            .state
            .submit_decision(&request.game_id, &request.request_id, &request.response)
            .await
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&view).map_err(|error| error.to_string())
    }

    #[tool(description = "End or abandon an interactive game")]
    fn end_game(&self, Parameters(request): Parameters<GameIdRequest>) -> Result<String, String> {
        let view = self.state.end_game(&request.game_id).map_err(|error| error.to_string())?;
        serde_json::to_string(&view).map_err(|error| error.to_string())
    }

    #[tool(
        description = "Start resuming a persisted interactive game from its last committed decision; returns a resume job id and ETA to poll with get_resume_job"
    )]
    async fn resume_game(&self, Parameters(request): Parameters<GameIdRequest>) -> Result<String, String> {
        let view = self
            .state
            .resume_game(&request.game_id)
            .await
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&view).map_err(|error| error.to_string())
    }

    #[tool(description = "Poll a resume job for replay progress, ETA, and the resulting game state")]
    fn get_resume_job(&self, Parameters(request): Parameters<ResumeJobRequest>) -> Result<String, String> {
        let view = self
            .state
            .get_resume_job(&request.job_id)
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&view).map_err(|error| error.to_string())
    }

    #[tool(description = "Read recent diagnostics log lines: card compilation progress and live simulation/policy tracing")]
    fn get_diagnostics_log(&self, Parameters(request): Parameters<GetDiagnosticsLogRequest>) -> Result<String, String> {
        let lines = request.lines.unwrap_or(200).clamp(1, 2000);
        let view = self
            .state
            .get_diagnostics_log(lines, request.contains.as_deref())
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&view).map_err(|error| error.to_string())
    }

    #[tool(description = "Read a page of events from one interactive or simulated game's log")]
    async fn get_game_log(&self, Parameters(request): Parameters<GetGameLogRequest>) -> Result<String, String> {
        let offset = request.offset.unwrap_or(0);
        let limit = request.limit.unwrap_or(200);
        if let Some(page) = self.state.get_interactive_game_log(&request.game_id, offset, limit) {
            return serde_json::to_string(&page).map_err(|error| error.to_string());
        }
        let page = self
            .state
            .get_game_log(&request.game_id, offset, limit)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("game not found: {}", request.game_id))?;
        serde_json::to_string(&page).map_err(|error| error.to_string())
    }
}

#[tool_handler(
    name = "mtg-mcp",
    version = "0.1.0",
    instructions = "Commander deck validation, seeded batch simulation, and interactive games where an MCP client can pilot human seats through legal actions and typed decisions."
)]
impl ServerHandler for MtgMcpServer {}
