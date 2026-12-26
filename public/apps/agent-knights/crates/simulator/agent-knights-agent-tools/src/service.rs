use std::{str::FromStr, sync::Arc};

use agent_knights_core::{
    CoreError, GameActionId, GameActionsView, GameId, GameMessage, GameStateView, HistoryPageRequest, MessageId, MessageNarrator,
    MessagePageRequest, MessageRoundView, SeatToken, ThoughtId, ThoughtPageRequest, Token, UpdateBatch, UpdateCursor,
    UpdateEvent,
};
use agent_knights_game::{GameError, GameHandle, GameService, SeatHandle};
use agent_knights_mtg::{CARD_SEARCH_DEFAULT_LIMIT, CARD_SEARCH_MAX_LIMIT, CardIndex, CardSearchQuery, CardSearchResponse};
use agent_knights_thoughts::ThoughtService;
use agent_knights_wire::{bearer_token, ensure_no_token_leak, resolve_page_limit, resolve_updates_timeout};

use crate::{dto::*, error::AgentToolError};

const CARD_SEARCH_FORMATS: &[&str] = &[
    "standard",
    "future",
    "historic",
    "timeless",
    "gladiator",
    "pioneer",
    "explorer",
    "modern",
    "legacy",
    "pauper",
    "vintage",
    "penny",
    "commander",
    "oathbreaker",
    "standardbrawl",
    "brawl",
    "alchemy",
    "paupercommander",
    "duel",
    "oldschool",
    "premodern",
];

/// Shared seat/viewer/search tool operations over the simulator services.
/// Mounted by the MCP adapter and called in-process by integrated agents.
#[derive(Clone)]
pub struct AgentTools {
    games: GameService,
    thoughts: ThoughtService,
    cards: CardIndex,
    narrator: Option<Arc<dyn MessageNarrator>>,
}

impl AgentTools {
    pub fn new(games: GameService, thoughts: ThoughtService) -> Self {
        let cards = CardIndex::new(games.catalog().cards_json_path().to_path_buf());
        Self {
            games,
            thoughts,
            cards,
            narrator: None,
        }
    }

    /// Attach the optional TTS narrator that pre-caches table-talk clips when
    /// a seat submits a message.
    pub fn with_message_narrator(mut self, narrator: Option<Arc<dyn MessageNarrator>>) -> Self {
        self.narrator = narrator;
        self
    }

    pub fn games(&self) -> &GameService { &self.games }

    pub async fn get_game_state(&self, request: GetGameStateRequest) -> Result<GameStateViewDto, AgentToolError> {
        let (game, token) = self.resolve_viewer_game(request.game_id, request.token)?;
        let viewer = game.viewer(token.as_ref())?;
        let state = viewer.state();
        Ok(GameStateViewDto::from(&state))
    }

    pub async fn get_game_history(&self, request: GetGameHistoryRequest) -> Result<HistoryPageDto, AgentToolError> {
        let (game, token) = self.resolve_viewer_game(request.game_id, request.token)?;
        let viewer = game.viewer(token.as_ref())?;
        let page = HistoryPageRequest::new(request.offset.unwrap_or(0), resolve_page_limit(request.limit)?)?;
        let history = viewer.history(page).await?;
        Ok(HistoryPageDto::from(&history))
    }

    pub async fn get_game_messages(&self, request: GetGameMessagesRequest) -> Result<MessagePageDto, AgentToolError> {
        let (game, token) = self.resolve_viewer_game(request.game_id, request.token)?;
        let viewer = game.viewer(token.as_ref())?;
        let page = MessagePageRequest::new(request.after.map(MessageId::from_raw), resolve_page_limit(request.limit)?)?;
        let messages = viewer.messages(page)?;
        Ok(MessagePageDto::from(&messages))
    }

    pub async fn search_cards(&self, request: SearchCardsRequest) -> Result<CardSearchResponse, AgentToolError> {
        let query = resolve_card_search(request)?;
        let cards = self.cards.clone();
        tokio::task::spawn_blocking(move || cards.search(&query))
            .await
            .map_err(|error| AgentToolError::CardSearch(format!("card search task failed: {error}")))?
            .map_err(AgentToolError::from)
    }

    pub async fn get_game_actions(&self, request: GetGameActionsRequest) -> Result<GameActionsViewDto, AgentToolError> {
        let (_, game, seat) = self.resolve_seat(request.game_id, request.seat_token)?;
        let actions = seat.get_game_actions();
        let recent = match &actions {
            GameActionsView::MessagePending(round) => recent_message_context(&game, round),
            GameActionsView::Pending(_)
            | GameActionsView::Waiting
            | GameActionsView::Eliminated
            | GameActionsView::Terminal(_) => Vec::new(),
        };
        Ok(GameActionsViewDto::from_view_with_messages(&actions, &recent))
    }

    pub async fn record_thought(&self, request: RecordThoughtRequest) -> Result<ThoughtDto, AgentToolError> {
        let token = self.resolve_seat_token(request.seat_token)?;
        self.ensure_no_token_leak(&request.text, &[token.as_str()])?;
        let journal = self.thoughts.journal(&token)?;
        let thought = journal.record(request.text).await?;
        Ok(ThoughtDto::from(&thought))
    }

    pub async fn get_thoughts(&self, request: GetThoughtsRequest) -> Result<ThoughtPageDto, AgentToolError> {
        let token = self.resolve_seat_token(request.seat_token)?;
        let journal = self.thoughts.journal(&token)?;
        let page = ThoughtPageRequest::new(request.after.map(ThoughtId::from_raw), resolve_page_limit(request.limit)?)?;
        let thoughts = journal.entries(page).await?;
        Ok(ThoughtPageDto::from(&thoughts))
    }

    pub async fn send_game_message(&self, request: SendGameMessageRequest) -> Result<GameMessageDto, AgentToolError> {
        let (token, game, seat) = self.resolve_seat(request.game_id, request.seat_token)?;
        self.ensure_no_token_leak(&request.text, &[token.as_str()])?;
        let message = seat.send_message(request.text).await?;
        if let Some(narrator) = &self.narrator {
            let settings = game.runtime_settings();
            narrator.prefetch(message.seat, &message.text, &settings.tts).await;
        }
        Ok(GameMessageDto::from(&message))
    }

    pub async fn pass_game_message_priority(
        &self,
        request: PassGameMessagePriorityRequest,
    ) -> Result<PassMessagePriorityResponse, AgentToolError> {
        let (_, _, seat) = self.resolve_seat(request.game_id, request.seat_token)?;
        let round: Option<MessageRoundView> = seat.pass_message_priority().await?;
        Ok(PassMessagePriorityResponse::from(round))
    }

    pub async fn get_game_updates(&self, request: GetGameUpdatesRequest) -> Result<UpdateBatchDto, AgentToolError> {
        let (_, game, seat) = self.resolve_seat(request.game_id, request.seat_token)?;
        let after = request.cursor.map(UpdateCursor::from_raw);
        let timeout = resolve_updates_timeout(request.timeout_ms);
        let mut stream = seat.subscribe_updates(after)?;
        let batch = match tokio::time::timeout(timeout, stream.next()).await {
            Ok(Some(batch)) => batch,
            Ok(None) => empty_update_batch(&game, after),
            Err(_) => empty_update_batch(&game, after),
        };
        let has_pending = batch.events.iter().any(event_triggers_seat_state);
        let seat_state = if has_pending {
            match seat.state() {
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
        Ok(UpdateBatchDto::from_batch_with_messages(&batch, seat_state.as_ref(), &recent))
    }

    pub async fn submit_game_action(&self, request: SubmitGameActionRequest) -> Result<SubmitGameActionResponse, AgentToolError> {
        let (token, _, seat) = self.resolve_seat(request.game_id, request.seat_token)?;
        let action_id = parse_action_id(&request.action_id)?;
        let payload = request.action.into_core();
        let pending = match seat.get_game_actions() {
            GameActionsView::Pending(action) => Some(action),
            GameActionsView::MessagePending(_)
            | GameActionsView::Waiting
            | GameActionsView::Eliminated
            | GameActionsView::Terminal(_) => None,
        };
        let thought = request
            .thought
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        let (payload, journal_thought) = if let Some(pending) = pending.as_ref().filter(|action| action.action_id == action_id) {
            let accepted = pending.parse_submission(payload)?;
            let significant = pending.submission_is_significant(accepted.payload());
            if significant && thought.is_none() {
                return Err(AgentToolError::invalid(
                    "thought is required for this significant game action",
                ));
            }
            // Routine passes, mana steps, and mechanical cost steps stay out of
            // the journal even when a chatty model narrates them.
            let journal_thought = if significant {
                if let Some(thought) = &thought {
                    self.ensure_no_token_leak(thought, &[token.as_str()])?;
                    Some(thought.clone())
                } else {
                    None
                }
            } else {
                None
            };
            (accepted.into_payload(), journal_thought)
        } else {
            (payload, None)
        };
        let outcome = match seat.submit_game_action(action_id, payload).await {
            Ok(outcome) => outcome,
            Err(GameError::Core(CoreError::ActionRejected(rejection))) => {
                let retry = match seat.get_game_actions() {
                    GameActionsView::Pending(action) => toon_format::encode_default(&PendingGameActionDto::from(&action))
                        .unwrap_or_else(|_| "call get_game_actions to see the unchanged pending action".to_owned()),
                    GameActionsView::MessagePending(_)
                    | GameActionsView::Waiting
                    | GameActionsView::Eliminated
                    | GameActionsView::Terminal(_) => {
                        "call get_game_actions to see the unchanged pending action".to_owned()
                    }
                };
                return Err(AgentToolError::ActionRejected { rejection, retry });
            }
            Err(error) => return Err(AgentToolError::from(error)),
        };
        // Action is committed; a journal I/O failure is reported as a partial
        // success instead of masking the committed submission with an error.
        let thought_error = if let Some(thought) = journal_thought {
            match self.thoughts.journal(&token) {
                Ok(journal) => match journal.record(thought).await {
                    Ok(_) => None,
                    Err(error) => Some(error.to_string()),
                },
                Err(error) => Some(error.to_string()),
            }
        } else {
            None
        };
        if let Some(error) = &thought_error {
            eprintln!("warning: action {action_id} committed but thought journaling failed: {error}");
        }
        let view = seat.state();
        Ok(SubmitGameActionResponse {
            outcome: SubmissionOutcomeDto::from(&outcome),
            view: GameStateViewDto::from(&view),
            thought_error,
        })
    }

    fn resolve_seat_token(&self, explicit: String) -> Result<SeatToken, AgentToolError> {
        let token = normalize_token_arg(explicit);
        if token.is_empty() {
            return Err(AgentToolError::invalid("seat_token is required"));
        }
        Ok(SeatToken::new(token))
    }

    fn resolve_seat(
        &self,
        game_id: Option<String>,
        seat_token: String,
    ) -> Result<(SeatToken, GameHandle, SeatHandle), AgentToolError> {
        let token = self.resolve_seat_token(seat_token)?;
        let game_id = match game_id {
            Some(raw) => parse_game_id(&raw)?,
            None => self.games.verify_seat_scope(&token)?.game_id,
        };
        let game = self.games.game(game_id)?;
        let seat = game.seat(&token)?;
        Ok((token, game, seat))
    }

    fn resolve_viewer_game(
        &self,
        game_id: Option<String>,
        token: Option<String>,
    ) -> Result<(GameHandle, Option<Token>), AgentToolError> {
        let token = token.map(normalize_token_arg).filter(|raw| !raw.is_empty()).map(Token::new);
        let game_id = match game_id {
            Some(raw) => parse_game_id(&raw)?,
            None => {
                let token = token
                    .as_ref()
                    .ok_or_else(|| AgentToolError::invalid("game_id is required unless a token is supplied"))?;
                self.games.verify_token(token)?.game_id
            }
        };
        let game = self.games.game(game_id)?;
        Ok((game, token))
    }

    fn ensure_no_token_leak(&self, text: &str, extra_tokens: &[&str]) -> Result<(), AgentToolError> {
        ensure_no_token_leak(text, extra_tokens).map_err(AgentToolError::from)
    }
}

fn parse_game_id(raw: &str) -> Result<GameId, AgentToolError> {
    GameId::from_str(raw).map_err(|error| AgentToolError::invalid(format!("invalid game_id: {error}")))
}

fn parse_action_id(raw: &str) -> Result<GameActionId, AgentToolError> {
    GameActionId::from_str(raw).map_err(|error| AgentToolError::invalid(format!("invalid action_id: {error}")))
}

fn normalize_token_arg(raw: String) -> String {
    let trimmed = raw.trim().trim_matches(['"', '\'']).trim();
    let token = bearer_token(trimmed).unwrap_or(trimmed);
    token.trim().trim_matches(['"', '\'']).trim().to_owned()
}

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

fn empty_update_batch(game: &GameHandle, cursor: Option<UpdateCursor>) -> UpdateBatch {
    UpdateBatch {
        cursor: cursor.unwrap_or_else(|| UpdateCursor::from_raw(0)),
        events: Vec::new(),
        metadata: game.metadata(),
    }
}

fn event_triggers_seat_state(event: &UpdateEvent) -> bool {
    match event {
        UpdateEvent::GameActionPending(_) => true,
        UpdateEvent::MessagePriority(_) => true,
        UpdateEvent::MessagePosted(_)
        | UpdateEvent::MessagePriorityExpired { .. }
        | UpdateEvent::MessageRoundClosed { .. }
        | UpdateEvent::GameFinished(_) => false,
    }
}

fn clean_search_text(value: Option<String>) -> Option<String> {
    value.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty())
}

fn resolve_search_colors(field: &str, colors: Option<Vec<String>>) -> Result<Vec<String>, AgentToolError> {
    let Some(colors) = colors else {
        return Ok(Vec::new());
    };
    let mut normalized = Vec::new();
    for color in colors {
        let color = color.trim().to_ascii_uppercase();
        if color.is_empty() {
            continue;
        }
        if !matches!(color.as_str(), "W" | "U" | "B" | "R" | "G") {
            return Err(AgentToolError::invalid(format!(
                "invalid {field} color `{color}`; expected one of W, U, B, R, G"
            )));
        }
        if !normalized.contains(&color) {
            normalized.push(color);
        }
    }
    Ok(normalized)
}

fn resolve_card_search(request: SearchCardsRequest) -> Result<CardSearchQuery, AgentToolError> {
    let query = clean_search_text(request.query);
    let name = clean_search_text(request.name);
    let oracle_text = clean_search_text(request.oracle_text);
    let type_line = clean_search_text(request.type_line);
    let colors = resolve_search_colors("colors", request.colors)?;
    let color_identity = resolve_search_colors("color_identity", request.color_identity)?;
    let format = clean_search_text(request.format).map(|value| value.to_ascii_lowercase());
    if let Some(format) = &format
        && !CARD_SEARCH_FORMATS.contains(&format.as_str())
    {
        return Err(AgentToolError::invalid(format!(
            "unknown format `{format}`; expected a Scryfall legality key such as commander, standard, modern, legacy, or pauper"
        )));
    }
    for (label, value) in [
        ("mana_value_min", request.mana_value_min),
        ("mana_value_max", request.mana_value_max),
    ] {
        if let Some(value) = value
            && (!value.is_finite() || value < 0.0)
        {
            return Err(AgentToolError::invalid(format!(
                "{label} must be a non-negative finite number"
            )));
        }
    }
    if let (Some(min), Some(max)) = (request.mana_value_min, request.mana_value_max)
        && min > max
    {
        return Err(AgentToolError::invalid(
            "mana_value_min must be less than or equal to mana_value_max",
        ));
    }
    if query.is_none()
        && name.is_none()
        && oracle_text.is_none()
        && type_line.is_none()
        && colors.is_empty()
        && color_identity.is_empty()
        && request.mana_value_min.is_none()
        && request.mana_value_max.is_none()
        && format.is_none()
    {
        return Err(AgentToolError::invalid(
            "search_cards requires at least one filter: query, name, oracle_text, type_line, colors, color_identity, mana_value_min, mana_value_max, or format",
        ));
    }
    let limit = request.limit.unwrap_or(CARD_SEARCH_DEFAULT_LIMIT);
    if limit == 0 {
        return Err(AgentToolError::invalid("limit must be greater than 0"));
    }
    Ok(CardSearchQuery {
        query,
        name,
        oracle_text,
        type_line,
        colors,
        color_identity,
        mana_value_min: request.mana_value_min,
        mana_value_max: request.mana_value_max,
        format,
        limit: limit.min(CARD_SEARCH_MAX_LIMIT),
        offset: request.offset.unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_arg_accepts_any_case_bearer_and_quotes() {
        assert_eq!(normalize_token_arg("\"BeArEr ak1.a.b.c\"".to_owned()), "ak1.a.b.c");
        assert_eq!(normalize_token_arg("  ak1.x.y.z  ".to_owned()), "ak1.x.y.z");
        assert!(agent_knights_wire::SEAT_HANDLE_PREFIXES.contains(&"ak1."));
        assert!(agent_knights_wire::SEAT_HANDLE_PREFIXES.contains(&"ak2."));
    }
}
