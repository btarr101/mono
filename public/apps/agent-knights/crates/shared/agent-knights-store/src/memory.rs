use std::collections::HashMap;

use agent_knights_core::{
    CommittedGameAction, CoreError, GameId, GameListPage, GameMessage, GameMetadata, GameRecord, GameStore, GameTimeline,
    HistoryEvent, HistoryPage, HistoryPageRequest, InMemoryGameTimeline, ListGamesRequest, MessagePage, MessagePageRequest,
    MessageStore, NewHistoryEvent, SeatId, SeatScope, Thought, ThoughtId, ThoughtPage, ThoughtPageRequest, ThoughtStore,
    ViewerRole, pagination::next_offset,
};
use chrono::{DateTime, Utc};
use parking_lot::Mutex;

#[derive(Default)]
pub struct MemoryStore {
    games: Mutex<HashMap<GameId, GameRecord>>,
    game_actions: Mutex<Vec<CommittedGameAction>>,
    timeline: InMemoryGameTimeline,
    messages: Mutex<HashMap<GameId, Vec<GameMessage>>>,
    thoughts: Mutex<HashMap<SeatScope, Vec<Thought>>>,
}

impl MemoryStore {
    pub fn new() -> Self { Self::default() }
}

impl GameStore for MemoryStore {
    fn save_game(&self, record: &GameRecord) -> Result<(), CoreError> {
        self.games.lock().insert(record.metadata.game_id, record.clone());
        Ok(())
    }

    fn update_game_metadata(&self, metadata: &GameMetadata) -> Result<(), CoreError> {
        let mut games = self.games.lock();
        let Some(record) = games.get_mut(&metadata.game_id) else {
            return Err(CoreError::GameNotFound(metadata.game_id));
        };
        record.metadata = metadata.clone();
        Ok(())
    }

    fn append_game_action(&self, action: &CommittedGameAction) -> Result<(), CoreError> {
        self.game_actions.lock().push(action.clone());
        Ok(())
    }

    fn game_actions(&self, game_id: GameId) -> Result<Vec<CommittedGameAction>, CoreError> {
        Ok(self
            .game_actions
            .lock()
            .iter()
            .filter(|action| action.game_id == game_id)
            .cloned()
            .collect())
    }

    fn remove_game_action(&self, game_id: GameId, action_id: agent_knights_core::GameActionId) -> Result<(), CoreError> {
        self.game_actions
            .lock()
            .retain(|action| !(action.game_id == game_id && action.action_id == action_id));
        Ok(())
    }

    fn game_record(&self, game_id: GameId) -> Result<Option<GameRecord>, CoreError> {
        Ok(self.games.lock().get(&game_id).cloned())
    }

    fn games_page(&self, page: ListGamesRequest) -> Result<GameListPage, CoreError> {
        let page = ListGamesRequest::new(page.offset, page.limit)?;
        let mut games: Vec<GameMetadata> = self.games.lock().values().map(|record| record.metadata.clone()).collect();
        games.sort_by(|left, right| {
            right
                .created_at
                .cmp(&left.created_at)
                .then_with(|| left.game_id.cmp(&right.game_id))
        });
        let total = games.len();
        let page_games = games.into_iter().skip(page.offset).take(page.limit).collect();
        Ok(GameListPage {
            games: page_games,
            total,
            next_offset: next_offset(total, page.offset, page.limit),
        })
    }
}

impl GameTimeline for MemoryStore {
    fn append(&self, game_id: GameId, event: NewHistoryEvent) -> Result<HistoryEvent, CoreError> {
        self.timeline.append(game_id, event)
    }

    fn history_page(
        &self,
        game_id: GameId,
        page: &HistoryPageRequest,
        role: ViewerRole,
        viewer_seat: Option<SeatId>,
    ) -> Result<HistoryPage, CoreError> {
        self.timeline.history_page(game_id, page, role, viewer_seat)
    }

    fn thoughts_page(&self, scope: SeatScope, page: &ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        self.timeline.thoughts_page(scope, page)
    }

    fn latest_thought_id(&self, scope: SeatScope) -> Result<Option<ThoughtId>, CoreError> {
        self.timeline.latest_thought_id(scope)
    }

    fn remove_events_after(&self, game_id: GameId, cutoff: DateTime<Utc>) -> Result<usize, CoreError> {
        let removed = self.timeline.remove_events_after(game_id, cutoff)?;
        let mut removed_thoughts = 0usize;
        for thoughts in self.thoughts.lock().values_mut() {
            let before = thoughts.len();
            thoughts.retain(|thought| thought.game_id != game_id || thought.created_at <= cutoff);
            removed_thoughts += before - thoughts.len();
        }
        Ok(removed + removed_thoughts)
    }
}

impl MessageStore for MemoryStore {
    fn append_message(&self, message: &GameMessage) -> Result<(), CoreError> {
        self.messages.lock().entry(message.game_id).or_default().push(message.clone());
        Ok(())
    }

    fn messages_for_game(&self, game_id: GameId) -> Result<Vec<GameMessage>, CoreError> {
        let mut messages = self.messages.lock().get(&game_id).cloned().unwrap_or_default();
        messages.sort_by_key(|message| message.message_id);
        Ok(messages)
    }

    fn message_page(&self, game_id: GameId, page: MessagePageRequest) -> Result<MessagePage, CoreError> {
        let page = MessagePageRequest::new(page.after, page.limit)?;
        let mut messages: Vec<GameMessage> = self
            .messages
            .lock()
            .get(&game_id)
            .map(|messages| {
                messages
                    .iter()
                    .filter(|message| page.after.map_or(true, |after| message.message_id.raw() > after.raw()))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        messages.sort_by_key(|message| message.message_id);
        let has_more = messages.len() > page.limit;
        messages.truncate(page.limit);
        let next = if has_more {
            messages.last().map(|message| message.message_id)
        } else {
            None
        };
        Ok(MessagePage {
            messages,
            next,
            round: None,
        })
    }
}

impl ThoughtStore for MemoryStore {
    fn append_thought(&self, thought: &Thought) -> Result<(), CoreError> {
        self.thoughts
            .lock()
            .entry(SeatScope::new(thought.game_id, thought.seat))
            .or_default()
            .push(thought.clone());
        Ok(())
    }

    fn thought_page(&self, scope: SeatScope, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        let page = ThoughtPageRequest::new(page.after, page.limit)?;
        let mut thoughts: Vec<Thought> = self
            .thoughts
            .lock()
            .get(&scope)
            .map(|thoughts| {
                thoughts
                    .iter()
                    .filter(|thought| page.after.map_or(true, |after| thought.thought_id.raw() > after.raw()))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        thoughts.sort_by_key(|thought| thought.thought_id);
        let has_more = thoughts.len() > page.limit;
        thoughts.truncate(page.limit);
        let next = if has_more {
            thoughts.last().map(|thought| thought.thought_id)
        } else {
            None
        };
        Ok(ThoughtPage { thoughts, next })
    }
}
