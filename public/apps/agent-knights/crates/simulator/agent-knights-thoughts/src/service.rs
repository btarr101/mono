use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
};

use agent_knights_core::{
    CoreError, GameTimeline, HistoryPayload, NewHistoryEvent, SeatScope, SeatToken, Thought, ThoughtId, ThoughtPage,
    ThoughtPageRequest, ThoughtRecorded, ThoughtStore, TokenSigner,
};
use chrono::{DateTime, Utc};
use tokio::sync::Mutex as AsyncMutex;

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
    scope_sequences: Mutex<HashMap<SeatScope, Arc<AsyncMutex<ScopeSequence>>>>,
}

#[derive(Default)]
struct ScopeSequence {
    last_id: Option<u64>,
}

const RECENT_THOUGHT_LOOKBACK: usize = 5;
const EXACT_DUPLICATE_WINDOW_SECONDS: i64 = 120;
const NEAR_DUPLICATE_WINDOW_SECONDS: i64 = 60;
const NEAR_DUPLICATE_MIN_TOKENS: usize = 4;
const NEAR_DUPLICATE_OVERLAP_NUMERATOR: usize = 3;
const NEAR_DUPLICATE_OVERLAP_DENOMINATOR: usize = 4;

impl ThoughtService {
    pub fn new(config: ThoughtServiceConfig) -> Self {
        Self {
            inner: Arc::new(ThoughtServiceInner {
                config,
                scope_sequences: Mutex::new(HashMap::new()),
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

    fn scope_sequence(&self, scope: SeatScope) -> Arc<AsyncMutex<ScopeSequence>> {
        let mut sequences = match self.inner.scope_sequences.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        sequences
            .entry(scope)
            .or_insert_with(|| Arc::new(AsyncMutex::new(ScopeSequence::default())))
            .clone()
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
        let now = Utc::now();
        let normalized = normalize_thought_text(&text);
        // One async lock per (game, seat) keeps check+append serialized for
        // that journal without blocking every game/seat behind one mutex.
        let scope_sequence = self.service.scope_sequence(self.scope);
        let mut sequence = scope_sequence.lock().await;
        if !normalized.is_empty() {
            let tokens = thought_tokens(&normalized);
            let recent = self
                .service
                .inner
                .config
                .timeline
                .latest_thoughts(self.scope, RECENT_THOUGHT_LOOKBACK)
                .await?;
            if let Some(previous) = recent
                .iter()
                .rev()
                .find(|thought| is_duplicate_thought(thought, &normalized, &tokens, now))
            {
                return Ok(previous.clone());
            }
        }
        let next_id = match sequence.last_id {
            Some(last_id) => last_id + 1,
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
        // Reserve the id before writing so a partial write failure burns the
        // id instead of letting the next note collide with it.
        sequence.last_id = Some(next_id);
        let thought = Thought {
            thought_id: ThoughtId::from_raw(next_id),
            game_id: self.scope.game_id,
            seat: self.scope.seat,
            text,
            created_at: now,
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

        Ok(thought)
    }

    pub async fn entries(&self, page: ThoughtPageRequest) -> Result<ThoughtPage, CoreError> {
        let page = ThoughtPageRequest::new(page.after, page.limit)?;
        self.service.inner.config.timeline.thoughts_page(self.scope, &page).await
    }
}

fn normalize_thought_text(text: &str) -> String {
    let mut normalized = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !normalized.is_empty() {
            normalized.push(' ');
        }
        for ch in word.chars() {
            normalized.extend(ch.to_lowercase());
        }
    }
    normalized
}

fn thought_tokens(normalized: &str) -> BTreeSet<&str> {
    normalized
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect()
}

fn is_duplicate_thought<'a>(previous: &Thought, normalized: &str, tokens: &BTreeSet<&'a str>, now: DateTime<Utc>) -> bool {
    let age = now - previous.created_at;
    if age > chrono::Duration::seconds(EXACT_DUPLICATE_WINDOW_SECONDS) {
        return false;
    }
    let previous_normalized = normalize_thought_text(&previous.text);
    if previous_normalized == normalized {
        return true;
    }
    if age > chrono::Duration::seconds(NEAR_DUPLICATE_WINDOW_SECONDS) {
        return false;
    }
    let previous_tokens = thought_tokens(&previous_normalized);
    if tokens.len() < NEAR_DUPLICATE_MIN_TOKENS || previous_tokens.len() < NEAR_DUPLICATE_MIN_TOKENS {
        return false;
    }
    let intersection = tokens
        .iter()
        .copied()
        .filter(|token| previous_tokens.contains(*token))
        .count();
    let union = tokens.len() + previous_tokens.len() - intersection;
    union > 0 && intersection * NEAR_DUPLICATE_OVERLAP_DENOMINATOR >= union * NEAR_DUPLICATE_OVERLAP_NUMERATOR
}
