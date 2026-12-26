use std::sync::Arc;

use agent_knights_core::{
    GameActionId, GameActionPayload, GameActionsView, GameMessage, GameMetadata, GameStateView, HistoryPage, HistoryPageRequest,
    MessageId, MessagePage, MessagePageRequest, MessageRoundId, MessageRoundView, SeatId, SeatToken, SubmissionOutcome, Token,
    TokenRole, UpdateCursor, ViewerRole,
};

use crate::{
    error::GameResult,
    game::{Game, GameRuntimeSettings, GameSettingsPatch, UpdateStream},
};

#[derive(Clone)]
pub struct GameHandle {
    pub game: Arc<Game>,
}

impl GameHandle {
    pub fn new(game: Arc<Game>) -> Self { Self { game } }

    pub fn game_id(&self) -> agent_knights_core::GameId { self.game.id }

    pub fn metadata(&self) -> GameMetadata { self.game.metadata() }

    pub fn runtime_settings(&self) -> GameRuntimeSettings { self.game.runtime_settings() }

    pub fn tts_enabled(&self) -> bool { self.game.tts_enabled() }

    pub fn viewer(&self, token: Option<&Token>) -> GameResult<Viewer> {
        match token {
            None => Ok(Viewer::Public(PublicHandle { game: self.clone() })),
            Some(token) => {
                let claims = self.game.verify_token(token)?;
                match claims.role {
                    TokenRole::Seat => {
                        let seat = self.game.seat_from_claims(claims)?;
                        Ok(Viewer::Seat(SeatHandle {
                            game: self.clone(),
                            seat,
                        }))
                    }
                    TokenRole::Spectator => Ok(Viewer::Spectator(SpectatorHandle { game: self.clone() })),
                    TokenRole::Admin => Ok(Viewer::Admin(AdminHandle { game: self.clone() })),
                }
            }
        }
    }

    pub fn seat(&self, token: &SeatToken) -> GameResult<SeatHandle> {
        let seat = self.game.verify_seat_token(token)?;
        Ok(SeatHandle {
            game: self.clone(),
            seat,
        })
    }
}

#[derive(Clone)]
pub struct PublicHandle {
    game: GameHandle,
}

impl PublicHandle {
    pub fn state(&self) -> GameStateView { self.game.game.public_state_view() }

    pub async fn history(&self, page: HistoryPageRequest) -> GameResult<HistoryPage> {
        self.game.game.history_page(ViewerRole::Public, None, &page).await
    }

    pub fn messages(&self, page: MessagePageRequest) -> GameResult<MessagePage> { self.game.game.messages_page(&page) }
}

#[derive(Clone)]
pub struct SeatHandle {
    game: GameHandle,
    seat: SeatId,
}

impl SeatHandle {
    pub fn seat(&self) -> SeatId { self.seat }

    pub fn state(&self) -> GameStateView { self.game.game.seat_state_view(self.seat) }

    pub fn get_game_actions(&self) -> GameActionsView { self.game.game.get_game_actions(self.seat) }

    pub fn subscribe_updates(&self, after: Option<UpdateCursor>) -> GameResult<UpdateStream> {
        self.game.game.subscribe_updates(self.seat, after)
    }

    pub async fn send_message(&self, text: String) -> GameResult<GameMessage> {
        self.game.game.send_message(self.seat, text).await
    }

    pub async fn pass_message_priority(&self) -> GameResult<Option<MessageRoundView>> {
        self.game.game.pass_message_priority(self.seat).await
    }

    pub async fn submit_game_action(&self, action_id: GameActionId, action: GameActionPayload) -> GameResult<SubmissionOutcome> {
        self.game.game.submit_game_action(self.seat, action_id, action).await
    }
}

#[derive(Clone)]
pub struct SpectatorHandle {
    game: GameHandle,
}

impl SpectatorHandle {
    pub fn state(&self) -> GameStateView { self.game.game.full_state_view() }
}

#[derive(Clone)]
pub struct AdminHandle {
    game: GameHandle,
}

impl AdminHandle {
    pub fn state(&self) -> GameStateView { self.game.game.full_state_view() }

    pub fn settings(&self) -> GameRuntimeSettings { self.game.runtime_settings() }

    pub async fn update_settings(&self, patch: GameSettingsPatch) -> GameResult<GameRuntimeSettings> {
        self.game.game.admin_update_settings(patch).await
    }

    pub async fn end_game(&self) -> GameResult<()> { self.game.game.admin_end_game().await }

    pub async fn clear_message_priority_round(&self) -> GameResult<Option<MessageRoundId>> {
        self.game.game.admin_clear_message_round().await
    }
}

#[derive(Clone)]
pub enum Viewer {
    Public(PublicHandle),
    Seat(SeatHandle),
    Spectator(SpectatorHandle),
    Admin(AdminHandle),
}

impl Viewer {
    pub fn role(&self) -> ViewerRole {
        match self {
            Viewer::Public(_) => ViewerRole::Public,
            Viewer::Seat(_) => ViewerRole::Seat,
            Viewer::Spectator(_) => ViewerRole::Spectator,
            Viewer::Admin(_) => ViewerRole::Admin,
        }
    }

    fn viewer_seat(&self) -> Option<SeatId> {
        match self {
            Viewer::Public(_) => None,
            Viewer::Seat(handle) => Some(handle.seat),
            Viewer::Spectator(_) => None,
            Viewer::Admin(_) => None,
        }
    }

    fn game_handle(&self) -> &GameHandle {
        match self {
            Viewer::Public(handle) => &handle.game,
            Viewer::Seat(handle) => &handle.game,
            Viewer::Spectator(handle) => &handle.game,
            Viewer::Admin(handle) => &handle.game,
        }
    }

    pub fn state(&self) -> GameStateView {
        match self {
            Viewer::Public(handle) => handle.state(),
            Viewer::Seat(handle) => handle.state(),
            Viewer::Spectator(handle) => handle.state(),
            Viewer::Admin(handle) => handle.state(),
        }
    }

    pub async fn history(&self, page: HistoryPageRequest) -> GameResult<HistoryPage> {
        self.game_handle()
            .game
            .history_page(self.role(), self.viewer_seat(), &page)
            .await
    }

    pub fn messages(&self, page: MessagePageRequest) -> GameResult<MessagePage> { self.game_handle().game.messages_page(&page) }

    pub fn message(&self, message_id: MessageId) -> GameResult<Option<GameMessage>> {
        self.game_handle().game.message_by_id(message_id)
    }
}
