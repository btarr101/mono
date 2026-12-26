use std::collections::HashMap;

use agent_knights_core::{
    CachedMessageAudio, CommittedGameAction, CoreError, GameId, GameListPage, GameMessage, GameMetadata, GameRecord, GameSetup,
    GameStore, GameTimeline, HistoryEvent, HistoryPage, HistoryPageRequest, InMemoryGameTimeline, ListGamesRequest,
    MessageAudioStore, MessagePage, MessagePageRequest, MessageStore, NewHistoryEvent, SeatId, SeatScope, Thought, ThoughtId,
    ThoughtPage, ThoughtPageRequest, ThoughtRecordOutcome, ThoughtStore, ViewerRole, pagination::next_offset,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use parking_lot::Mutex;

#[derive(Default)]
pub struct MemoryStore {
    games: Mutex<HashMap<GameId, GameRecord>>,
    game_actions: Mutex<Vec<CommittedGameAction>>,
    timeline: InMemoryGameTimeline,
    messages: Mutex<HashMap<GameId, Vec<GameMessage>>>,
    message_audio: Mutex<HashMap<String, CachedMessageAudio>>,
    thoughts: Mutex<HashMap<SeatScope, Vec<Thought>>>,
}

impl MemoryStore {
    pub fn new() -> Self { Self::default() }
}

#[async_trait]
impl GameStore for MemoryStore {
    async fn save_game(&self, record: &GameRecord) -> Result<(), CoreError> {
        self.games.lock().insert(record.metadata.game_id, record.clone());
        Ok(())
    }

    async fn update_game_metadata(&self, metadata: &GameMetadata) -> Result<(), CoreError> {
        let mut games = self.games.lock();
        let Some(record) = games.get_mut(&metadata.game_id) else {
            return Err(CoreError::GameNotFound(metadata.game_id));
        };
        record.metadata = metadata.clone();
        Ok(())
    }

    async fn update_game_setup(&self, game_id: GameId, setup: &GameSetup) -> Result<(), CoreError> {
        let mut games = self.games.lock();
        let Some(record) = games.get_mut(&game_id) else {
            return Err(CoreError::GameNotFound(game_id));
        };
        record.setup = setup.clone();
        Ok(())
    }

    async fn append_game_action(&self, action: &CommittedGameAction) -> Result<(), CoreError> {
        self.game_actions.lock().push(action.clone());
        Ok(())
    }

    async fn game_actions(&self, game_id: GameId) -> Result<Vec<CommittedGameAction>, CoreError> {
        Ok(self
            .game_actions
            .lock()
            .iter()
            .filter(|action| action.game_id == game_id)
            .cloned()
            .collect())
    }

    async fn remove_game_action(&self, game_id: GameId, action_id: agent_knights_core::GameActionId) -> Result<(), CoreError> {
        self.game_actions
            .lock()
            .retain(|action| !(action.game_id == game_id && action.action_id == action_id));
        Ok(())
    }

    async fn game_record(&self, game_id: GameId) -> Result<Option<GameRecord>, CoreError> {
        Ok(self.games.lock().get(&game_id).cloned())
    }

    async fn games_page(&self, page: ListGamesRequest) -> Result<GameListPage, CoreError> {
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

#[async_trait]
impl GameTimeline for MemoryStore {
    async fn append(&self, game_id: GameId, event: NewHistoryEvent) -> Result<HistoryEvent, CoreError> {
        self.timeline.append(game_id, event).await
    }

    async fn append_many(&self, game_id: GameId, events: Vec<NewHistoryEvent>) -> Result<Vec<HistoryEvent>, CoreError> {
        self.timeline.append_many(game_id, events).await
    }

    async fn history_page(
        &self,
        game_id: GameId,
        page: &HistoryPageRequest,
        role: ViewerRole,
        viewer_seat: Option<SeatId>,
    ) -> Result<HistoryPage, CoreError> {
        self.timeline.history_page(game_id, page, role, viewer_seat).await
    }

    async fn thoughts_page(&self, scope: SeatScope, page: &ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        self.timeline.thoughts_page(scope, page).await
    }

    async fn latest_thoughts(&self, scope: SeatScope, limit: usize) -> Result<Vec<Thought>, CoreError> {
        self.timeline.latest_thoughts(scope, limit).await
    }

    async fn latest_thought_id(&self, scope: SeatScope) -> Result<Option<ThoughtId>, CoreError> {
        self.timeline.latest_thought_id(scope).await
    }

    async fn remove_events_after(&self, game_id: GameId, cutoff: DateTime<Utc>) -> Result<usize, CoreError> {
        let removed = self.timeline.remove_events_after(game_id, cutoff).await?;
        let mut removed_thoughts = 0usize;
        for thoughts in self.thoughts.lock().values_mut() {
            let before = thoughts.len();
            thoughts.retain(|thought| thought.game_id != game_id || thought.created_at <= cutoff);
            removed_thoughts += before - thoughts.len();
        }
        Ok(removed + removed_thoughts)
    }
}

#[async_trait]
impl MessageStore for MemoryStore {
    async fn append_message(&self, message: &GameMessage) -> Result<(), CoreError> {
        self.messages.lock().entry(message.game_id).or_default().push(message.clone());
        Ok(())
    }

    async fn messages_for_game(&self, game_id: GameId) -> Result<Vec<GameMessage>, CoreError> {
        let mut messages = self.messages.lock().get(&game_id).cloned().unwrap_or_default();
        messages.sort_by_key(|message| message.message_id);
        Ok(messages)
    }

    async fn message_page(&self, game_id: GameId, page: MessagePageRequest) -> Result<MessagePage, CoreError> {
        let page = page.validated()?;
        let mut messages = self.messages.lock().get(&game_id).cloned().unwrap_or_default();
        messages.sort_by_key(|message| message.message_id);
        match page {
            MessagePageRequest::After { after, limit } => {
                messages.retain(|message| after.map_or(true, |after| message.message_id.raw() > after.raw()));
                let has_more = messages.len() > limit;
                messages.truncate(limit);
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
            MessagePageRequest::Latest { limit } => {
                let skip = messages.len().saturating_sub(limit);
                messages.drain(..skip);
                Ok(MessagePage {
                    messages,
                    next: None,
                    round: None,
                })
            }
        }
    }
}

#[async_trait]
impl MessageAudioStore for MemoryStore {
    async fn message_audio(&self, cache_key: &str) -> Result<Option<CachedMessageAudio>, CoreError> {
        Ok(self.message_audio.lock().get(cache_key).cloned())
    }

    async fn store_message_audio(&self, audio: &CachedMessageAudio) -> Result<(), CoreError> {
        self.message_audio.lock().insert(audio.cache_key.clone(), audio.clone());
        Ok(())
    }
}

#[async_trait]
impl ThoughtStore for MemoryStore {
    async fn append_thought(&self, thought: &Thought) -> Result<(), CoreError> {
        self.thoughts
            .lock()
            .entry(SeatScope::new(thought.game_id, thought.seat))
            .or_default()
            .push(thought.clone());
        Ok(())
    }

    async fn record_thought(&self, thought: &Thought) -> Result<ThoughtRecordOutcome, CoreError> {
        self.append_thought(thought).await?;
        self.timeline.append(thought.game_id, thought.timeline_event()).await?;
        Ok(ThoughtRecordOutcome::Recorded)
    }

    async fn thought_page(&self, scope: SeatScope, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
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
