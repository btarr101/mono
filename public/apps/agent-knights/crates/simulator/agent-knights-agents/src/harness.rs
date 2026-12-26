use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use agent_knights_agent_tools::AgentTools;
use agent_knights_core::{GameId, SeatAgentKind, SeatAgentSettings, SeatId};
use agent_knights_game::GameService;
use tokio::sync::watch;

use crate::{
    error::AgentError,
    provider::ChatModel,
    session::{AgentSessionConfig, run_seat_agent},
    status::{AgentRunStateKind, AgentRunStatus, StatusHandle},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct AgentKey {
    game_id: GameId,
    seat: SeatId,
}

struct SessionEntry {
    settings: SeatAgentSettings,
    cancel: watch::Sender<bool>,
    status: StatusHandle,
    join: tokio::task::JoinHandle<()>,
}

/// Owns integrated seat sessions keyed by `(game_id, seat)` and reconciles
/// them from per-game seat agent settings.
#[derive(Clone)]
pub struct HarnessManager {
    games: GameService,
    tools: AgentTools,
    model: Arc<dyn ChatModel>,
    session_config: AgentSessionConfig,
    sessions: Arc<Mutex<HashMap<AgentKey, SessionEntry>>>,
}

impl HarnessManager {
    pub fn new(games: GameService, tools: AgentTools, model: Arc<dyn ChatModel>, session_config: AgentSessionConfig) -> Self {
        Self {
            games,
            tools,
            model,
            session_config,
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Registered as the `GameService` game-live hook: start integrated seats
    /// for a newly created or resumed game from its runtime settings.
    pub fn on_game_live(&self, game_id: GameId) {
        let harness = self.clone();
        tokio::spawn(async move {
            let seat_agents = match harness.games.game(game_id) {
                Ok(game) => game.runtime_settings().seat_agents,
                Err(error) => {
                    eprintln!("agent harness: failed to read live game {game_id}: {error}");
                    return;
                }
            };
            if let Err(error) = harness.apply_game_settings(game_id, seat_agents).await {
                eprintln!("agent harness: failed to start game {game_id}: {error}");
            }
        });
    }

    /// Spawn a reconcile task after an admin settings update changes per-seat
    /// agent mode or startup prompts.
    pub fn sync_game_settings(&self, game_id: GameId, seat_agents: Vec<SeatAgentSettings>) {
        let harness = self.clone();
        tokio::spawn(async move {
            if let Err(error) = harness.apply_game_settings(game_id, seat_agents).await {
                eprintln!("agent harness: failed to apply settings for game {game_id}: {error}");
            }
        });
    }

    async fn apply_game_settings(&self, game_id: GameId, seat_agents: Vec<SeatAgentSettings>) -> Result<(), AgentError> {
        let metadata = self.games.game_metadata(game_id).await?;
        if seat_agents.len() != metadata.seats.len() {
            return Err(AgentError::Config(format!(
                "seat_agents must have one entry per seat ({}), got {}",
                metadata.seats.len(),
                seat_agents.len()
            )));
        }
        for (seat_metadata, settings) in metadata.seats.iter().zip(seat_agents) {
            let settings = settings.normalized().map_err(|error| AgentError::Config(error.to_string()))?;
            if settings.kind == SeatAgentKind::Integrated {
                self.start_seat(game_id, seat_metadata.seat, settings).await?;
            } else {
                self.stop_seat(game_id, seat_metadata.seat);
            }
        }
        Ok(())
    }

    /// Start (or ensure) an integrated session for one seat. Replaces a
    /// running session when its settings (startup prompt) changed.
    pub async fn start_seat(&self, game_id: GameId, seat: SeatId, settings: SeatAgentSettings) -> Result<(), AgentError> {
        let settings = settings.normalized().map_err(|error| AgentError::Config(error.to_string()))?;
        if settings.kind != SeatAgentKind::Integrated {
            self.stop_seat(game_id, seat);
            return Ok(());
        }
        let key = AgentKey { game_id, seat };
        {
            let sessions = self.sessions.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(entry) = sessions.get(&key) {
                let state = entry.status.get().state;
                if entry.settings == settings && !matches!(state, AgentRunStateKind::Stopped | AgentRunStateKind::Error) {
                    return Ok(());
                }
            }
        }
        let metadata = self.games.game_metadata(game_id).await?;
        let position = metadata
            .seats
            .iter()
            .position(|seat_metadata| seat_metadata.seat == seat)
            .ok_or_else(|| AgentError::Config(format!("seat {seat} is not part of game {game_id}")))?;
        let tokens = self.games.game_tokens(game_id).await?;
        let seat_token = tokens
            .seat_tokens
            .get(position)
            .cloned()
            .ok_or_else(|| AgentError::Config(format!("no seat token available for game {game_id} seat {seat}")))?;
        let status = StatusHandle::new(game_id, seat);
        let (cancel, cancel_rx) = watch::channel(false);
        let tools = self.tools.clone();
        let model = self.model.clone();
        let session_config = AgentSessionConfig {
            startup_prompt: settings.startup_prompt.clone(),
            ..self.session_config.clone()
        };
        let task_status = status.clone();
        let join = tokio::spawn(async move {
            let result = run_seat_agent(tools, seat_token, model, session_config, task_status.clone(), cancel_rx).await;
            match result {
                Ok(()) => task_status.set(AgentRunStateKind::Stopped, None),
                Err(error) => {
                    eprintln!("agent error on game {game_id} seat {seat}: {error}");
                    task_status.set(AgentRunStateKind::Error, Some(error.to_string()));
                }
            }
        });
        let mut sessions = self.sessions.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(previous) = sessions.insert(
            key,
            SessionEntry {
                settings,
                cancel,
                status,
                join,
            },
        ) {
            let _ = previous.cancel.send(true);
            previous.join.abort();
        }
        Ok(())
    }

    /// Stop an integrated seat session, if any. Returns whether a session existed.
    pub fn stop_seat(&self, game_id: GameId, seat: SeatId) -> bool {
        let mut sessions = self.sessions.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(entry) = sessions.remove(&AgentKey { game_id, seat }) else {
            return false;
        };
        let _ = entry.cancel.send(true);
        entry.join.abort();
        entry
            .status
            .set(AgentRunStateKind::Stopped, Some("stopped by server".to_owned()));
        true
    }

    /// Stop every integrated seat session.
    pub fn stop_all(&self) {
        let sessions = self.sessions.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        for entry in sessions.values() {
            let _ = entry.cancel.send(true);
            entry.join.abort();
            entry
                .status
                .set(AgentRunStateKind::Stopped, Some("server shutdown".to_owned()));
        }
    }

    /// Status snapshot for all known sessions of a game.
    pub fn statuses(&self, game_id: GameId) -> Vec<AgentRunStatus> {
        let sessions = self.sessions.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut statuses: Vec<AgentRunStatus> = sessions
            .iter()
            .filter(|(key, _)| key.game_id == game_id)
            .map(|(_, entry)| entry.status.get())
            .collect();
        statuses.sort_by_key(|status| status.seat.index());
        statuses
    }
}
