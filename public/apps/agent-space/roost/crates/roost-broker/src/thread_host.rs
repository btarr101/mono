//! Generic boundary to a host that owns native agent threads (the Zed fork's
//! Agent Thread API in production, an in-memory fake in tests).

use std::{
    collections::HashMap,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadState {
    Idle,
    Running,
    AwaitingConfirmation,
    Failed,
    Closed,
}

#[derive(Clone, Debug)]
pub struct CreateThreadRequest {
    pub workspace: String,
    pub title: String,
    pub profile: Option<String>,
    pub model: Option<String>,
    pub instructions: Option<String>,
    pub initial_prompt: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CreatedThread {
    pub thread_id: String,
    pub state: ThreadState,
}

#[derive(Clone, Debug)]
pub struct PromptRequest {
    pub text: String,
    pub client_request_id: String,
    pub interrupt: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PromptOutcome {
    Accepted { turn_id: Option<String> },
    Busy,
}

#[derive(Clone, Debug, Serialize)]
pub struct ThreadStateInfo {
    pub thread_id: String,
    pub state: ThreadState,
    pub turn_id: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ThreadEvent {
    TurnCompleted { thread_id: String, turn_id: Option<String> },
    TurnFailed { thread_id: String, error: String },
    StateChanged { thread_id: String, state: ThreadState },
    ThreadClosed { thread_id: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ThreadEventEnvelope {
    pub sequence: u64,
    pub event: ThreadEvent,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ThreadEventPage {
    pub last_sequence: u64,
    pub resync_required: bool,
    pub events: Vec<ThreadEventEnvelope>,
}

#[derive(Debug, Error)]
pub enum ThreadHostError {
    #[error("thread host unavailable: {0}")]
    Unavailable(String),
    #[error("thread {0} was not found")]
    NotFound(String),
    #[error("thread host rejected the request: {0}")]
    Rejected(String),
}

#[async_trait]
pub trait ThreadHost: Send + Sync {
    async fn create_thread(&self, request: CreateThreadRequest) -> Result<CreatedThread, ThreadHostError>;
    async fn prompt(&self, thread_id: &str, request: PromptRequest) -> Result<PromptOutcome, ThreadHostError>;
    async fn thread_state(&self, thread_id: &str) -> Result<ThreadStateInfo, ThreadHostError>;
    async fn events(&self, after_sequence: u64) -> Result<ThreadEventPage, ThreadHostError>;
}


#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FakePrompt {
    pub text: String,
    pub client_request_id: String,
}

#[derive(Clone, Debug)]
struct FakeThread {
    state: ThreadState,
    instructions: Option<String>,
    prompts: Vec<FakePrompt>,
    turn_id: Option<String>,
    last_error: Option<String>,
}

/// In-memory thread host for tests and local dry-runs.
#[derive(Default)]
pub struct FakeThreadHost {
    threads: Mutex<HashMap<String, FakeThread>>,
    event_log: Mutex<Vec<ThreadEventEnvelope>>,
    next_thread: AtomicU64,
    next_turn: AtomicU64,
}

impl FakeThreadHost {
    pub fn new() -> Self { Self::default() }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, FakeThread>> {
        self.threads.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn prompts(&self, thread_id: &str) -> Vec<FakePrompt> {
        self.lock()
            .get(thread_id)
            .map(|thread| thread.prompts.clone())
            .unwrap_or_default()
    }

    pub fn instructions(&self, thread_id: &str) -> Option<String> {
        self.lock().get(thread_id).and_then(|thread| thread.instructions.clone())
    }

    pub fn complete_turn(&self, thread_id: &str) -> Option<ThreadEvent> {
        let mut threads = self.lock();
        let thread = threads.get_mut(thread_id)?;
        thread.state = ThreadState::Idle;
        let turn_id = thread.turn_id.take();
        Some(ThreadEvent::TurnCompleted {
            thread_id: thread_id.to_owned(),
            turn_id,
        })
    }

    pub fn fail_turn(&self, thread_id: &str, error: &str) -> Option<ThreadEvent> {
        let mut threads = self.lock();
        let thread = threads.get_mut(thread_id)?;
        thread.state = ThreadState::Failed;
        thread.turn_id = None;
        thread.last_error = Some(error.to_owned());
        Some(ThreadEvent::TurnFailed {
            thread_id: thread_id.to_owned(),
            error: error.to_owned(),
        })
    }

    pub fn set_state(&self, thread_id: &str, state: ThreadState) {
        if let Some(thread) = self.lock().get_mut(thread_id) {
            thread.state = state;
        }
    }

    pub fn forget_thread(&self, thread_id: &str) {
        self.lock().remove(thread_id);
    }

    pub fn push_event(&self, event: ThreadEvent) -> u64 {
        let mut log = self.event_log.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let sequence = log.last().map(|envelope| envelope.sequence).unwrap_or(0) + 1;
        log.push(ThreadEventEnvelope { sequence, event });
        sequence
    }
}

#[async_trait]
impl ThreadHost for FakeThreadHost {
    async fn create_thread(&self, request: CreateThreadRequest) -> Result<CreatedThread, ThreadHostError> {
        let thread_id = format!("fake-thread-{}", self.next_thread.fetch_add(1, Ordering::Relaxed) + 1);
        let mut prompts = Vec::new();
        let state = if let Some(prompt) = request.initial_prompt {
            prompts.push(FakePrompt {
                text: prompt,
                client_request_id: format!("initial-{thread_id}"),
            });
            ThreadState::Running
        } else {
            ThreadState::Idle
        };
        let turn_id =
            (state == ThreadState::Running).then(|| format!("fake-turn-{}", self.next_turn.fetch_add(1, Ordering::Relaxed) + 1));
        self.lock().insert(
            thread_id.clone(),
            FakeThread {
                state,
                instructions: request.instructions,
                prompts,
                turn_id,
                last_error: None,
            },
        );
        Ok(CreatedThread { thread_id, state })
    }

    async fn prompt(&self, thread_id: &str, request: PromptRequest) -> Result<PromptOutcome, ThreadHostError> {
        let mut threads = self.lock();
        let thread = threads
            .get_mut(thread_id)
            .ok_or_else(|| ThreadHostError::NotFound(thread_id.to_owned()))?;
        match thread.state {
            ThreadState::Idle => {
                thread.state = ThreadState::Running;
                thread.prompts.push(FakePrompt {
                    text: request.text,
                    client_request_id: request.client_request_id,
                });
                let turn_id = format!("fake-turn-{}", self.next_turn.fetch_add(1, Ordering::Relaxed) + 1);
                thread.turn_id = Some(turn_id.clone());
                Ok(PromptOutcome::Accepted { turn_id: Some(turn_id) })
            }
            ThreadState::Running | ThreadState::AwaitingConfirmation => Ok(PromptOutcome::Busy),
            ThreadState::Failed | ThreadState::Closed => Err(ThreadHostError::Rejected(format!(
                "thread {thread_id} is not accepting prompts"
            ))),
        }
    }

    async fn thread_state(&self, thread_id: &str) -> Result<ThreadStateInfo, ThreadHostError> {
        let threads = self.lock();
        let thread = threads
            .get(thread_id)
            .ok_or_else(|| ThreadHostError::NotFound(thread_id.to_owned()))?;
        Ok(ThreadStateInfo {
            thread_id: thread_id.to_owned(),
            state: thread.state,
            turn_id: thread.turn_id.clone(),
            last_error: thread.last_error.clone(),
        })
    }

    async fn events(&self, after_sequence: u64) -> Result<ThreadEventPage, ThreadHostError> {
        let log = self.event_log.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let last_sequence = log.last().map(|envelope| envelope.sequence).unwrap_or(0);
        if after_sequence > last_sequence {
            return Ok(ThreadEventPage {
                last_sequence,
                resync_required: true,
                events: Vec::new(),
            });
        }
        let events = log
            .iter()
            .filter(|envelope| envelope.sequence > after_sequence)
            .cloned()
            .collect();
        Ok(ThreadEventPage {
            last_sequence,
            resync_required: false,
            events,
        })
    }
}
