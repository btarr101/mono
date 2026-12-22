use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex, Weak},
};

use agent_knights_core::{
    CoreError, GameTimeline, SeatScope, SeatToken, Thought, ThoughtId, ThoughtPage, ThoughtPageRequest, ThoughtRecordOutcome,
    ThoughtStore, TokenSigner,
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
    // Weak entries: a scope stays alive only while a journal still uses it, so
    // finished games drop out instead of accumulating forever.
    scope_sequences: Mutex<HashMap<SeatScope, Weak<AsyncMutex<ScopeSequence>>>>,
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
        let scope_sequence = self.scope_sequence(scope);
        Ok(ThoughtJournal {
            service: self.clone(),
            scope,
            scope_sequence,
        })
    }

    fn scope_sequence(&self, scope: SeatScope) -> Arc<AsyncMutex<ScopeSequence>> {
        let mut sequences = match self.inner.scope_sequences.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        sequences.retain(|_, sequence| sequence.strong_count() > 0);
        if let Some(existing) = sequences.get(&scope).and_then(Weak::upgrade) {
            return existing;
        }
        let sequence = Arc::new(AsyncMutex::new(ScopeSequence::default()));
        sequences.insert(scope, Arc::downgrade(&sequence));
        sequence
    }
}

#[derive(Clone)]
pub struct ThoughtJournal {
    service: ThoughtService,
    scope: SeatScope,
    scope_sequence: Arc<AsyncMutex<ScopeSequence>>,
}

impl ThoughtJournal {
    pub fn scope(&self) -> SeatScope { self.scope }

    pub async fn record(&self, text: String) -> Result<Thought, CoreError> {
        let now = Utc::now();
        let normalized = normalize_thought_text(&text);
        // One async lock per (game, seat) keeps check+append serialized for
        // that journal without blocking every game/seat behind one mutex.
        let mut sequence = self.scope_sequence.lock().await;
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

        let timeline_event_persisted = match &self.service.inner.config.thought_store {
            Some(store) => match store.record_thought(&thought).await? {
                ThoughtRecordOutcome::Recorded => true,
                ThoughtRecordOutcome::ThoughtOnly => false,
            },
            None => false,
        };
        if !timeline_event_persisted {
            self.service
                .inner
                .config
                .timeline
                .append(self.scope.game_id, thought.timeline_event())
                .await?;
        }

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

#[cfg(test)]
mod tests {
    use agent_knights_core::{GameId, InMemoryGameTimeline, SeatId};

    use super::*;

    fn service() -> (ThoughtService, TokenSigner) {
        let signer = TokenSigner::ephemeral();
        let timeline = Arc::new(InMemoryGameTimeline::new());
        let service = ThoughtService::new(ThoughtServiceConfig {
            token_signer: signer.clone(),
            timeline,
            thought_store: None,
        });
        (service, signer)
    }

    #[tokio::test]
    async fn idle_scope_sequences_are_evicted() {
        let (service, signer) = service();
        let first_game = GameId::new();
        let first_token = signer.issue_seat(first_game, SeatId::from_index(0)).unwrap();
        {
            let journal = service.journal(&first_token).unwrap();
            journal.record("first note".to_owned()).await.unwrap();
            assert_eq!(service.inner.scope_sequences.lock().unwrap().len(), 1);
        }

        let second_game = GameId::new();
        let second_token = signer.issue_seat(second_game, SeatId::from_index(0)).unwrap();
        let _second = service.journal(&second_token).unwrap();
        let sequences = service.inner.scope_sequences.lock().unwrap();
        assert_eq!(sequences.len(), 1);
        assert!(!sequences.contains_key(&SeatScope::new(first_game, SeatId::from_index(0))));
    }

    #[tokio::test]
    async fn reopened_scope_continues_ids_from_timeline() {
        let (service, signer) = service();
        let game = GameId::new();
        let token = signer.issue_seat(game, SeatId::from_index(0)).unwrap();
        let first = {
            let journal = service.journal(&token).unwrap();
            journal.record("first".to_owned()).await.unwrap()
        };
        let second = {
            let journal = service.journal(&token).unwrap();
            journal.record("second".to_owned()).await.unwrap()
        };
        assert_eq!(first.thought_id.raw(), 1);
        assert_eq!(second.thought_id.raw(), 2);
    }
}
