use std::sync::{Arc, RwLock};

use agent_knights_core::{GameId, SeatId};
use serde::{Serialize, Serializer};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRunStateKind {
    Starting,
    Waiting,
    Thinking,
    Acting,
    Stopped,
    Error,
}

fn serialize_game_id<S: Serializer>(game_id: &GameId, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&game_id.to_string())
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentRunStatus {
    #[serde(serialize_with = "serialize_game_id")]
    pub game_id: GameId,
    pub seat: SeatId,
    pub state: AgentRunStateKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Clone)]
pub struct StatusHandle {
    inner: Arc<RwLock<AgentRunStatus>>,
}

impl StatusHandle {
    pub fn new(game_id: GameId, seat: SeatId) -> Self {
        Self {
            inner: Arc::new(RwLock::new(AgentRunStatus {
                game_id,
                seat,
                state: AgentRunStateKind::Starting,
                message: None,
            })),
        }
    }

    pub fn set(&self, state: AgentRunStateKind, message: Option<String>) {
        let mut status = self.inner.write().unwrap_or_else(|poisoned| poisoned.into_inner());
        status.state = state;
        status.message = message;
    }

    pub fn get(&self) -> AgentRunStatus { self.inner.read().unwrap_or_else(|poisoned| poisoned.into_inner()).clone() }
}
