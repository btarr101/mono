use std::str::FromStr;

use agent_knights_core::{
    GameActionId, GameId, HistoryPageRequest, ListGamesRequest as CoreListGamesRequest, MessageId, MessagePageRequest,
    MessageRoundView, SeatToken, ThoughtId, ThoughtPageRequest, Token, UpdateBatch, UpdateCursor,
    pagination::{DEFAULT_PAGE_LIMIT, MAX_PAGE_LIMIT},
};
use agent_knights_game::{GameHandle, GameService};
use agent_knights_thoughts::ThoughtService;
use chrono::Duration;
use rmcp::{ServerHandler, handler::server::wrapper::Parameters, tool, tool_handler, tool_router};
use serde::Serialize;

use crate::dto::*;

const DEFAULT_UPDATES_TIMEOUT_MS: u64 = 30_000;

#[derive(Clone)]
pub struct AgentKnightsMcpServer {
    games: GameService,
    thoughts: ThoughtService,
}

fn to_toon<T: Serialize>(value: &T) -> Result<String, String> {
    toon_format::encode_default(value).map_err(|error| format!("encode TOON response: {error}"))
}

fn parse_game_id(raw: &str) -> Result<GameId, String> {
    GameId::from_str(raw).map_err(|error| format!("invalid game_id: {error}"))
}

fn parse_action_id(raw: &str) -> Result<GameActionId, String> {
    GameActionId::from_str(raw).map_err(|error| format!("invalid action_id: {error}"))
}

fn page_limit(limit: Option<usize>) -> usize { limit.unwrap_or(DEFAULT_PAGE_LIMIT).min(MAX_PAGE_LIMIT) }

fn empty_update_batch(game: &GameHandle, cursor: Option<UpdateCursor>) -> Result<UpdateBatch, String> {
    let metadata = game.metadata().map_err(|error| error.to_string())?;
    Ok(UpdateBatch {
        cursor: cursor.unwrap_or_else(|| UpdateCursor::from_raw(0)),
        events: Vec::new(),
        status: metadata.status,
        metadata,
    })
}

#[tool_router]
impl AgentKnightsMcpServer {
    pub fn new(games: GameService, thoughts: ThoughtService) -> Self { Self { games, thoughts } }

    #[tool(
        description = "Create a live Commander game from deck inputs and return game metadata plus one seat token per seat, a spectator token, and an admin token"
    )]
    pub async fn create_game(&self, Parameters(request): Parameters<CreateGameRequest>) -> Result<String, String> {
        let message_timeout = match request.message_timeout_ms {
            Some(milliseconds) => Some(Duration::milliseconds(
                i64::try_from(milliseconds).map_err(|error| format!("message_timeout_ms too large: {error}"))?,
            )),
            None => None,
        };
        let setup = agent_knights_core::GameSetup {
            decks: request.decks,
            deck_names: request.deck_names,
            player_names: request.player_names,
            base_seed: request.base_seed,
            max_turns: request.max_turns,
            message_timeout,
        };
        let created = self.games.create_game(setup).await.map_err(|error| error.to_string())?;
        to_toon(&CreatedGameResponse::from(&created))
    }

    #[tool(description = "List games with status and metadata")]
    pub async fn list_games(&self, Parameters(request): Parameters<ListGamesRequest>) -> Result<String, String> {
        let page = CoreListGamesRequest::new(request.offset.unwrap_or(0), page_limit(request.limit))
            .map_err(|error| error.to_string())?;
        let page = self.games.games(page).map_err(|error| error.to_string())?;
        to_toon(&GameListPageDto::from(&page))
    }

    #[tool(description = "Read a game's public metadata and status")]
    pub async fn get_game(&self, Parameters(request): Parameters<GetGameRequest>) -> Result<String, String> {
        let game_id = parse_game_id(&request.game_id)?;
        let game = self.games.game(game_id).map_err(|error| error.to_string())?;
        let metadata = game.metadata().map_err(|error| error.to_string())?;
        to_toon(&GameMetadataDto::from(&metadata))
    }

    #[tool(
        description = "Read game state filtered by the supplied token: public without a token, seat-specific with a seat token, or full with spectator/admin tokens"
    )]
    pub async fn get_game_state(&self, Parameters(request): Parameters<GetGameStateRequest>) -> Result<String, String> {
        let game_id = parse_game_id(&request.game_id)?;
        let game = self.games.game(game_id).map_err(|error| error.to_string())?;
        let token = request.token.map(Token::new);
        let viewer = game.viewer(token.as_ref()).map_err(|error| error.to_string())?;
        let state = viewer.state().map_err(|error| error.to_string())?;
        to_toon(&GameStateViewDto::from(&state))
    }

    #[tool(description = "Read a page of game history filtered by the supplied token's role")]
    pub async fn get_game_history(&self, Parameters(request): Parameters<GetGameHistoryRequest>) -> Result<String, String> {
        let game_id = parse_game_id(&request.game_id)?;
        let game = self.games.game(game_id).map_err(|error| error.to_string())?;
        let token = request.token.map(Token::new);
        let viewer = game.viewer(token.as_ref()).map_err(|error| error.to_string())?;
        let page =
            HistoryPageRequest::new(request.offset.unwrap_or(0), page_limit(request.limit)).map_err(|error| error.to_string())?;
        let history = viewer.history(page).map_err(|error| error.to_string())?;
        to_toon(&HistoryPageDto::from(&history))
    }

    #[tool(description = "Read a page of the public game message board and any active message priority round")]
    pub async fn get_game_messages(&self, Parameters(request): Parameters<GetGameMessagesRequest>) -> Result<String, String> {
        let game_id = parse_game_id(&request.game_id)?;
        let game = self.games.game(game_id).map_err(|error| error.to_string())?;
        let token = request.token.map(Token::new);
        let viewer = game.viewer(token.as_ref()).map_err(|error| error.to_string())?;
        let page = MessagePageRequest::new(request.after.map(MessageId::from_raw), page_limit(request.limit))
            .map_err(|error| error.to_string())?;
        let messages = viewer.messages(page).map_err(|error| error.to_string())?;
        to_toon(&MessagePageDto::from(&messages))
    }

    #[tool(description = "Read this seat's pending game action, waiting state, or terminal result")]
    pub async fn get_game_actions(&self, Parameters(request): Parameters<GetGameActionsRequest>) -> Result<String, String> {
        let game_id = parse_game_id(&request.game_id)?;
        let game = self.games.game(game_id).map_err(|error| error.to_string())?;
        let seat = game
            .seat(&SeatToken::new(request.seat_token))
            .map_err(|error| error.to_string())?;
        let actions = seat.get_game_actions().map_err(|error| error.to_string())?;
        to_toon(&GameActionsViewDto::from(&actions))
    }

    #[tool(description = "Record a private thought in the seat token's journal")]
    pub async fn record_thought(&self, Parameters(request): Parameters<RecordThoughtRequest>) -> Result<String, String> {
        let token = SeatToken::new(request.seat_token);
        let journal = self.thoughts.journal(&token).map_err(|error| error.to_string())?;
        let thought = journal.record(request.text).map_err(|error| error.to_string())?;
        to_toon(&ThoughtDto::from(&thought))
    }

    #[tool(description = "Read a page of the seat token's private thoughts")]
    pub async fn get_thoughts(&self, Parameters(request): Parameters<GetThoughtsRequest>) -> Result<String, String> {
        let token = SeatToken::new(request.seat_token);
        let journal = self.thoughts.journal(&token).map_err(|error| error.to_string())?;
        let page = ThoughtPageRequest::new(request.after.map(ThoughtId::from_raw), page_limit(request.limit))
            .map_err(|error| error.to_string())?;
        let thoughts = journal.entries(page).map_err(|error| error.to_string())?;
        to_toon(&ThoughtPageDto::from(&thoughts))
    }

    #[tool(description = "Post a message to the game's public message board when this seat may post")]
    pub async fn send_game_message(&self, Parameters(request): Parameters<SendGameMessageRequest>) -> Result<String, String> {
        let game_id = parse_game_id(&request.game_id)?;
        let game = self.games.game(game_id).map_err(|error| error.to_string())?;
        let seat = game
            .seat(&SeatToken::new(request.seat_token))
            .map_err(|error| error.to_string())?;
        let message = seat.send_message(request.text).map_err(|error| error.to_string())?;
        to_toon(&GameMessageDto::from(&message))
    }

    #[tool(description = "Pass this seat's message priority turn, if it holds the active message prompt")]
    pub async fn pass_game_message_priority(
        &self,
        Parameters(request): Parameters<PassGameMessagePriorityRequest>,
    ) -> Result<String, String> {
        let game_id = parse_game_id(&request.game_id)?;
        let game = self.games.game(game_id).map_err(|error| error.to_string())?;
        let seat = game
            .seat(&SeatToken::new(request.seat_token))
            .map_err(|error| error.to_string())?;
        let round: Option<MessageRoundView> = seat.pass_message_priority().map_err(|error| error.to_string())?;
        to_toon(&PassMessagePriorityResponse::from(round))
    }

    #[tool(
        description = "Long-poll this seat's update stream, bounded by timeout_ms; a timeout returns an empty event list with the cursor unchanged"
    )]
    pub async fn get_game_updates(&self, Parameters(request): Parameters<GetGameUpdatesRequest>) -> Result<String, String> {
        let game_id = parse_game_id(&request.game_id)?;
        let game = self.games.game(game_id).map_err(|error| error.to_string())?;
        let seat = game
            .seat(&SeatToken::new(request.seat_token))
            .map_err(|error| error.to_string())?;
        let after = request.cursor.map(UpdateCursor::from_raw);
        let timeout = std::time::Duration::from_millis(request.timeout_ms.unwrap_or(DEFAULT_UPDATES_TIMEOUT_MS));
        let mut stream = seat.subscribe_updates(after).map_err(|error| error.to_string())?;
        let batch = match tokio::time::timeout(timeout, stream.next()).await {
            Ok(Some(batch)) => batch,
            Ok(None) => empty_update_batch(&game, after)?,
            Err(_) => empty_update_batch(&game, after)?,
        };
        to_toon(&UpdateBatchDto::from(&batch))
    }

    #[tool(description = "Submit a game action for this seat's pending action_id and return the outcome plus updated seat view")]
    pub async fn submit_game_action(&self, Parameters(request): Parameters<SubmitGameActionRequest>) -> Result<String, String> {
        let game_id = parse_game_id(&request.game_id)?;
        let action_id = parse_action_id(&request.action_id)?;
        let payload = request.action.into_core();
        let game = self.games.game(game_id).map_err(|error| error.to_string())?;
        let seat = game
            .seat(&SeatToken::new(request.seat_token))
            .map_err(|error| error.to_string())?;
        let outcome = seat
            .submit_game_action(action_id, payload)
            .map_err(|error| error.to_string())?;
        let view = seat.state().map_err(|error| error.to_string())?;
        to_toon(&SubmitGameActionResponse {
            outcome: SubmissionOutcomeDto::from(&outcome),
            view: GameStateViewDto::from(&view),
        })
    }
}

#[tool_handler(
    name = "agent-knights",
    version = "0.1.0",
    instructions = "Controller-driven Commander games: create games, inspect role-filtered state/history/messages, exchange table talk, record private thoughts, wait for seat updates, and submit game actions. Tool results are TOON-encoded (Token-Oriented Object Notation) rather than JSON."
)]
impl ServerHandler for AgentKnightsMcpServer {}
