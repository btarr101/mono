use std::{collections::HashMap, sync::Arc};

use agent_knights_core::{
    CoreError, GameTimeline, HistoryPayload, NewHistoryEvent, SeatScope, SeatToken, Thought, ThoughtId, ThoughtPage,
    ThoughtPageRequest, ThoughtRecorded, ThoughtStore, TokenSigner,
};
use chrono::Utc;
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct ThoughtServiceConfig {
    pub token_signer: TokenSigner,
    pub timeline: Arc<dyn GameTimeline>,
    pub thought_store: Option<Arc<dyn ThoughtStore>>,
}

#[derive(Clone)]
pub struct ThoughtService {
    inner: Arc<ThoughtServiceInner>,
}

struct ThoughtServiceInner {
    config: ThoughtServiceConfig,
    next_thought_ids: Mutex<HashMap<SeatScope, u64>>,
}

impl ThoughtService {
    pub fn new(config: ThoughtServiceConfig) -> Self {
        Self {
            inner: Arc::new(ThoughtServiceInner {
                config,
                next_thought_ids: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn journal(&self, token: &SeatToken) -> Result<ThoughtJournal, CoreError> {
        let scope = self.inner.config.token_signer.verify_seat_scope(token)?;
        Ok(ThoughtJournal {
            service: self.clone(),
            scope,
        })
    }
}

#[derive(Clone)]
pub struct ThoughtJournal {
    service: ThoughtService,
    scope: SeatScope,
}

impl ThoughtJournal {
    pub fn scope(&self) -> SeatScope { self.scope }

    pub async fn record(&self, text: String) -> Result<Thought, CoreError> {
        let mut next_ids = self.service.inner.next_thought_ids.lock().await;
        let next_id = match next_ids.get(&self.scope).copied() {
            Some(last) => last + 1,
            None => {
                self.service
                    .inner
                    .config
                    .timeline
                    .latest_thought_id(self.scope)
                    .await?
                    .map(|id| id.raw())
                    .unwrap_or(0)
                    + 1
            }
        };
        let created_at = Utc::now();
        let thought = Thought {
            thought_id: ThoughtId::from_raw(next_id),
            game_id: self.scope.game_id,
            seat: self.scope.seat,
            text,
            created_at,
        };

        if let Some(store) = &self.service.inner.config.thought_store {
            store.append_thought(&thought).await?;
        }

        let recorded = ThoughtRecorded {
            thought_id: thought.thought_id,
            seat: thought.seat,
            text: thought.text.clone(),
            created_at: thought.created_at,
        };
        self.service
            .inner
            .config
            .timeline
            .append(
                self.scope.game_id,
                NewHistoryEvent::at_seat(thought.created_at, self.scope.seat, HistoryPayload::ThoughtRecorded(recorded)),
            )
            .await?;

        next_ids.insert(self.scope, next_id);
        Ok(thought)
    }

    pub async fn entries(&self, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        let page = ThoughtPageRequest::new(page.after, page.limit)?;
        self.service.inner.config.timeline.thoughts_page(self.scope, &page).await
    }
}
