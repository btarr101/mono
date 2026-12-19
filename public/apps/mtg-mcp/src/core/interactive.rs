use std::{
    collections::{HashMap, VecDeque},
    panic::{AssertUnwindSafe, catch_unwind},
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::Sender,
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use ironsmith::{
    ExecutionProgress, PlayerId,
    decision::{DecisionMaker, LegalAction},
    decisions::{
        context::{
            AttackersContext, BlockersContext, BooleanContext, ColorsContext, CountersContext, DistributeContext,
            ManaPaymentContext, NumberContext, OrderContext, PartitionContext, PriorityContext, ProliferateContext,
            SelectObjectsContext, SelectOptionsContext, TargetsContext, TextInputContext,
        },
        spec::{AttackerDeclaration, BlockerDeclaration},
    },
    engine::prelude::{CombatState, GameState, TriggerQueue, execute_turn_with},
    game_state::Target,
    mana_payment::ManaPaymentResponse,
    object::CounterType,
};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::watch;
use uuid::Uuid;

use super::{
    card_catalog::CardCatalog,
    decision::{
        DecisionReply, DecisionView, ManaPaymentAction, PendingDecisionSummary, PendingDecisionView, decision_reply_to_attackers,
        decision_reply_to_blockers, decision_reply_to_distribution, decision_reply_to_proliferate, decision_reply_to_targets,
        parse_decision_response,
    },
    deck::DeckSnapshot,
    game::{GameSetup, GameSummary, LogEvent, collect_turn_events, prepare_shared_commander_game, summarize_game},
    policy::BasicCommanderPolicy,
    store::{InteractiveGameRow, SimulationStore},
    view::{SeatGameView, build_seat_game_view},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeatController {
    Human,
    #[default]
    Policy,
}

impl FromStr for SeatController {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "human" | "agent" | "player" => Ok(SeatController::Human),
            "policy" | "ai" | "bot" => Ok(SeatController::Policy),
            other => bail!("unknown controller '{other}' (expected human or policy)"),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct InteractiveSeat {
    pub seat: usize,
    pub name: String,
    pub controller: SeatController,
    pub deck_name: String,
    pub commander: Vec<String>,
    pub source: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct InteractiveGameView {
    pub game_id: String,
    pub status: String,
    pub turn: u32,
    pub active_player: usize,
    pub priority_player: Option<usize>,
    pub phase: String,
    pub step: Option<String>,
    pub players: Vec<InteractiveSeat>,
    pub pending: Option<PendingDecisionSummary>,
    pub summary: Option<GameSummary>,
    pub winner_seat: Option<usize>,
    pub winner_name: Option<String>,
    pub reason: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct InteractiveGameViewResponse {
    pub game_id: String,
    #[serde(flatten)]
    pub view: SeatGameView,
    pub pending: Option<PendingDecisionView>,
}

#[derive(Clone, Debug, Serialize)]
pub struct InteractiveLogPage {
    pub game_id: String,
    pub status: String,
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub next_offset: Option<usize>,
    pub events: Vec<LogEvent>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResumeGameJobView {
    pub job_id: String,
    pub game_id: String,
    pub status: String,
    pub replayed: usize,
    pub total: usize,
    pub elapsed_ms: u64,
    pub eta_seconds: Option<u64>,
    pub error: Option<String>,
    pub game: Option<InteractiveGameView>,
}

pub struct InteractiveGameRequest {
    pub decks: Vec<DeckSnapshot>,
    pub player_names: Vec<String>,
    pub controllers: Vec<SeatController>,
    pub seed: u64,
    pub max_turns: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InteractiveGameSetup {
    pub decks: Vec<DeckSnapshot>,
    pub player_names: Vec<String>,
    pub controllers: Vec<SeatController>,
    pub seed: u64,
    pub max_turns: u32,
}

pub struct InteractiveGames {
    catalog: Arc<RwLock<CardCatalog>>,
    games: Mutex<HashMap<String, InteractiveGame>>,
    resume_jobs: Mutex<HashMap<String, ResumeJobRecord>>,
    store: Option<Arc<dyn SimulationStore>>,
    runtime: Option<tokio::runtime::Handle>,
}

#[derive(Clone)]
struct ResumeJobRecord {
    game_id: String,
    shared: Arc<GameShared>,
    started: Instant,
    total: usize,
}

#[derive(Clone)]
pub struct InteractiveGame {
    shared: Arc<GameShared>,
}

struct GameShared {
    game_id: String,
    seats: Vec<InteractiveSeat>,
    state: Mutex<InteractiveGameState>,
    log: Mutex<Vec<LogEvent>>,
    version_counter: AtomicU64,
    version: watch::Sender<u64>,
    stop: AtomicBool,
    store: Option<Arc<dyn SimulationStore>>,
    runtime: Option<tokio::runtime::Handle>,
}

#[derive(Clone, Copy)]
struct ReplayProgress {
    done: usize,
}

struct InteractiveGameState {
    status: String,
    turn: u32,
    active_player: usize,
    priority_player: Option<usize>,
    phase: String,
    step: Option<String>,
    pending: Option<PendingDecisionView>,
    pending_reply: Option<Sender<DecisionReply>>,
    views: Vec<SeatGameView>,
    summary: Option<GameSummary>,
    reason: Option<String>,
    error: Option<String>,
    replay_progress: Option<ReplayProgress>,
}

impl InteractiveGames {
    pub fn new(catalog: Arc<RwLock<CardCatalog>>) -> Self {
        Self {
            catalog,
            games: Mutex::new(HashMap::new()),
            resume_jobs: Mutex::new(HashMap::new()),
            store: None,
            runtime: None,
        }
    }

    pub fn with_store(mut self, store: Arc<dyn SimulationStore>) -> Self {
        self.store = Some(store);
        self.runtime = Some(tokio::runtime::Handle::current());
        self
    }

    pub async fn create_game(&self, request: InteractiveGameRequest) -> Result<InteractiveGameView> {
        if request.controllers.len() != request.decks.len() {
            bail!("controllers must match decks length");
        }
        if request.player_names.len() != request.decks.len() {
            bail!("player_names must match decks length");
        }

        let setup = InteractiveGameSetup {
            decks: request.decks,
            player_names: request.player_names,
            controllers: request.controllers,
            seed: request.seed,
            max_turns: request.max_turns,
        };
        let id = format!("game_{}", Uuid::new_v4());
        if let Some(store) = &self.store {
            let setup_json = serde_json::to_string(&setup)?;
            store.insert_interactive_game(&id, &setup_json).await?;
        }
        let seats = build_seats(&setup);
        let handle = self.spawn_game(id, seats, setup, None).await?;
        self.wait_for_ready(&handle).await
    }

    pub async fn resume_games(&self) -> Result<()> {
        let Some(store) = &self.store else {
            return Ok(());
        };
        let rows = store.interactive_games_to_resume().await?;
        for row in rows {
            if self.games.lock().contains_key(&row.id) {
                continue;
            }
            if let Err(error) = self.resume_row(row).await {
                eprintln!("failed to resume interactive game: {error}");
            }
        }
        Ok(())
    }

    pub async fn resume_game(&self, id: &str) -> Result<ResumeGameJobView> {
        let existing_job = self
            .resume_jobs
            .lock()
            .iter()
            .find_map(|(job_id, record)| (record.game_id == id).then(|| job_id.clone()));
        if let Some(job_id) = existing_job {
            let view = self.resume_job_view(&job_id)?;
            if view.status == "replaying" {
                return Ok(view);
            }
        }
        let store = self
            .store
            .clone()
            .ok_or_else(|| anyhow!("interactive game persistence is not configured"))?;
        let row = store
            .get_interactive_game(id)
            .await?
            .ok_or_else(|| anyhow!("game not found: {id}"))?;
        self.resume_row(row).await
    }

    pub fn get_resume_job(&self, job_id: &str) -> Result<ResumeGameJobView> { self.resume_job_view(job_id) }

    fn resume_job_view(&self, job_id: &str) -> Result<ResumeGameJobView> {
        let record = self
            .resume_jobs
            .lock()
            .get(job_id)
            .cloned()
            .ok_or_else(|| anyhow!("resume job not found: {job_id}"))?;
        let state = record.shared.state.lock();
        let replayed = state.replay_progress.map(|progress| progress.done).unwrap_or(record.total);
        let (status, error) = if state.replay_progress.is_some() {
            ("replaying".to_string(), None)
        } else if state.status == "aborted" || state.status == "stalled" {
            ("failed".to_string(), state.error.clone().or_else(|| state.reason.clone()))
        } else {
            ("ready".to_string(), None)
        };
        let elapsed = record.started.elapsed();
        let eta_seconds = if status == "replaying" && replayed > 0 {
            let remaining = record.total.saturating_sub(replayed);
            Some((elapsed.as_secs_f64() * remaining as f64 / replayed as f64).ceil() as u64)
        } else {
            None
        };
        let game = if status == "replaying" {
            None
        } else {
            Some(record.shared.game_view(&state))
        };
        Ok(ResumeGameJobView {
            job_id: job_id.to_string(),
            game_id: record.game_id,
            status,
            replayed,
            total: record.total,
            elapsed_ms: elapsed.as_millis() as u64,
            eta_seconds,
            error,
            game,
        })
    }

    async fn resume_row(&self, row: InteractiveGameRow) -> Result<ResumeGameJobView> {
        if row.status == "completed" {
            bail!("game {} is already completed", row.id);
        }
        let setup: InteractiveGameSetup = serde_json::from_str(&row.setup_json)?;
        let decisions: Vec<DecisionReply> = serde_json::from_str(&row.decisions_json).unwrap_or_default();

        if let Some(old) = self.games.lock().remove(&row.id) {
            old.shared.stop.store(true, Ordering::SeqCst);
            let _ = old.shared.state.lock().pending_reply.take();
        }
        if let Some(store) = &self.store {
            store.update_interactive_status(&row.id, "running", None, None).await?;
        }
        self.resume_jobs.lock().retain(|_, job| job.game_id != row.id);
        let total = decisions.len();
        let seats = build_seats(&setup);
        let handle = self.spawn_game(row.id, seats, setup, Some(decisions)).await?;
        let job_id = format!("resume_{}", Uuid::new_v4());
        self.resume_jobs.lock().insert(
            job_id.clone(),
            ResumeJobRecord {
                game_id: handle.shared.game_id.clone(),
                shared: handle.shared.clone(),
                started: Instant::now(),
                total,
            },
        );
        self.resume_job_view(&job_id)
    }

    async fn wait_for_ready(&self, handle: &InteractiveGame) -> Result<InteractiveGameView> {
        let mut version = handle.shared.version.subscribe();
        version
            .wait_for(|value| *value > 0)
            .await
            .map_err(|_| anyhow!("interactive game thread stopped before reporting state"))?;
        Ok(handle.update_view())
    }

    async fn spawn_game(
        &self,
        id: String,
        seats: Vec<InteractiveSeat>,
        setup: InteractiveGameSetup,
        replay_decisions: Option<Vec<DecisionReply>>,
    ) -> Result<InteractiveGame> {
        let initial_progress = replay_decisions.as_ref().map(|_| ReplayProgress { done: 0 });
        let replay_decisions = replay_decisions.unwrap_or_default();
        let shared = Arc::new(GameShared {
            game_id: id.clone(),
            seats,
            state: Mutex::new(InteractiveGameState {
                status: if initial_progress.is_some() {
                    "replaying".to_string()
                } else {
                    "running".to_string()
                },
                turn: 1,
                active_player: 0,
                priority_player: Some(0),
                phase: "beginning phase".to_string(),
                step: Some("untap step".to_string()),
                pending: None,
                pending_reply: None,
                views: Vec::new(),
                summary: None,
                reason: None,
                error: None,
                replay_progress: initial_progress,
            }),
            log: Mutex::new(Vec::new()),
            version_counter: AtomicU64::new(0),
            version: watch::channel(0u64).0,
            stop: AtomicBool::new(false),
            store: self.store.clone(),
            runtime: self.runtime.clone(),
        });
        let handle = InteractiveGame { shared: shared.clone() };
        let game_setup = GameSetup {
            player_names: setup.player_names,
            decks: setup.decks,
            seed: setup.seed,
            max_turns: setup.max_turns,
        };
        let controllers = setup.controllers;
        let catalog = self.catalog.clone();
        let thread_shared = shared.clone();
        thread::Builder::new()
            .name(format!("mtg-game-{id}"))
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| {
                    run_game_thread(thread_shared.clone(), catalog, game_setup, controllers, replay_decisions)
                }));
                match result {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => thread_shared.finish_aborted(error),
                    Err(payload) => thread_shared.finish_aborted(format!("game panicked: {}", panic_payload(payload))),
                }
            })
            .context("spawn interactive game thread")?;

        self.games.lock().insert(id, handle.clone());
        Ok(handle)
    }

    pub fn get(&self, id: &str) -> Result<InteractiveGame> {
        self.games
            .lock()
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow!("game not found: {id}"))
    }

    pub fn list(&self) -> Vec<InteractiveGameView> {
        let games: Vec<_> = self.games.lock().values().cloned().collect();
        let mut views: Vec<_> = games.into_iter().map(|game| game.update_view()).collect();
        views.sort_by(|left, right| left.game_id.cmp(&right.game_id));
        views
    }

    pub fn end_game(&self, id: &str) -> Result<InteractiveGameView> {
        let game = self.get(id)?;
        Ok(game.cancel())
    }
}

impl InteractiveGame {
    pub fn update_view(&self) -> InteractiveGameView {
        let state = self.shared.state.lock();
        self.shared.game_view(&state)
    }

    pub fn get_view(&self, seat: usize) -> Result<InteractiveGameViewResponse> {
        if seat >= self.shared.seats.len() {
            bail!("seat {seat} is out of range");
        }
        let state = self.shared.state.lock();
        let view = state
            .views
            .get(seat)
            .cloned()
            .ok_or_else(|| anyhow!("game view is not available yet"))?;
        let pending = state.pending.clone().filter(|pending| pending.player == seat);
        Ok(InteractiveGameViewResponse {
            game_id: self.shared.game_id.clone(),
            view,
            pending,
        })
    }

    pub fn get_legal_actions(&self, seat: usize) -> Result<PendingDecisionView> {
        if seat >= self.shared.seats.len() {
            bail!("seat {seat} is out of range");
        }
        let state = self.shared.state.lock();
        match state.status.as_str() {
            "running" => {}
            status => bail!("game is {status}"),
        }
        let pending = state.pending.clone().ok_or_else(|| anyhow!("no decision is pending"))?;
        if pending.player != seat {
            bail!("game is waiting on seat {}", pending.player);
        }
        Ok(pending)
    }

    pub async fn take_action(&self, request_id: &str, action_index: usize) -> Result<InteractiveGameView> {
        self.dispatch_reply(request_id, |pending| match &pending.decision {
            DecisionView::Priority { actions } => {
                if action_index >= actions.len() {
                    bail!("action_index {} is out of range", action_index);
                }
                Ok(DecisionReply::Priority(action_index))
            }
            other => bail!("pending decision is {}, not priority", other.kind()),
        })
        .await
    }

    pub async fn pass_priority(&self, request_id: &str) -> Result<InteractiveGameView> {
        self.dispatch_reply(request_id, |pending| match &pending.decision {
            DecisionView::Priority { actions } => {
                let index = actions
                    .iter()
                    .find(|action| action.kind == "pass_priority")
                    .map(|action| action.index)
                    .ok_or_else(|| anyhow!("pass_priority is not currently legal"))?;
                Ok(DecisionReply::Priority(index))
            }
            other => bail!("pending decision is {}, not priority", other.kind()),
        })
        .await
    }

    pub async fn submit_decision(&self, request_id: &str, response: &Value) -> Result<InteractiveGameView> {
        self.dispatch_reply(request_id, |pending| parse_decision_response(&pending.decision, response))
            .await
    }

    pub fn log_page(&self, offset: usize, limit: usize) -> InteractiveLogPage {
        let events = self.shared.log.lock();
        let total = events.len();
        let limit = limit.clamp(1, 1_000);
        let offset = offset.min(total);
        let end = (offset + limit).min(total);
        let page = events[offset..end].to_vec();
        let next_offset = (end < total).then_some(end);
        let status = self.shared.state.lock().status.clone();
        InteractiveLogPage {
            game_id: self.shared.game_id.clone(),
            status,
            offset,
            limit,
            total,
            next_offset,
            events: page,
        }
    }

    async fn dispatch_reply(
        &self,
        request_id: &str,
        build: impl FnOnce(&PendingDecisionView) -> Result<DecisionReply>,
    ) -> Result<InteractiveGameView> {
        let seen = self.shared.version_counter.load(Ordering::SeqCst);
        let (sender, reply) = {
            let mut state = self.shared.state.lock();
            if state.status != "running" {
                bail!("game is {}", state.status);
            }
            let pending = state.pending.clone().ok_or_else(|| anyhow!("no decision is pending"))?;
            if pending.request_id != request_id {
                bail!("stale request_id; current request is {}", pending.request_id);
            }
            let reply = build(&pending)?;
            let sender = state
                .pending_reply
                .take()
                .ok_or_else(|| anyhow!("game has no pending reply channel"))?;
            state.pending = None;
            (sender, reply)
        };
        sender
            .send(reply)
            .map_err(|_| anyhow!("interactive game thread has stopped"))?;

        let wait = async {
            let mut version = self.shared.version.subscribe();
            version.wait_for(|value| *value > seen).await.map(|_| ())
        };
        match tokio::time::timeout(Duration::from_secs(30), wait).await {
            Ok(Ok(())) => Ok(self.update_view()),
            Ok(Err(_)) => Err(anyhow!("interactive game thread has stopped")),
            Err(_) => Err(anyhow!(
                "engine is still resolving the previous decision; poll get_game until a new pending decision appears (game_id={})",
                self.shared.game_id
            )),
        }
    }

    fn cancel(&self) -> InteractiveGameView {
        self.shared.stop.store(true, Ordering::SeqCst);
        let sender = {
            let mut state = self.shared.state.lock();
            if state.status == "running" || state.status == "replaying" {
                state.status = "aborted".to_string();
                state.reason = Some("ended by client".to_string());
                state.pending = None;
                state.replay_progress = None;
                state.pending_reply.take()
            } else {
                None
            }
        };
        drop(sender);
        self.shared.bump();
        self.shared.persist_status("aborted", None, Some("ended by client"));
        self.update_view()
    }
}

impl GameShared {
    fn bump(&self) {
        let next = self.version_counter.fetch_add(1, Ordering::SeqCst) + 1;
        self.version.send_replace(next);
    }

    fn block_on_store<F>(&self, future: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let Some(runtime) = &self.runtime else {
            return;
        };
        let inside_runtime = tokio::runtime::Handle::try_current().is_ok();
        match runtime.runtime_flavor() {
            tokio::runtime::RuntimeFlavor::MultiThread => {
                if inside_runtime {
                    tokio::task::block_in_place(|| {
                        let _ = runtime.block_on(future);
                    });
                } else {
                    let _ = runtime.block_on(future);
                }
            }
            tokio::runtime::RuntimeFlavor::CurrentThread => {
                if inside_runtime {
                    runtime.spawn(future);
                } else {
                    let _ = runtime.block_on(future);
                }
            }
            _ => {
                runtime.spawn(future);
            }
        }
    }

    fn persist_status(&self, status: &str, summary_json: Option<&str>, error: Option<&str>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let id = self.game_id.clone();
        let status = status.to_string();
        let summary_json = summary_json.map(str::to_string);
        let error = error.map(str::to_string);
        self.block_on_store(async move {
            let _ = store
                .update_interactive_status(&id, &status, summary_json.as_deref(), error.as_deref())
                .await;
        });
    }

    fn persist_decisions(&self, decisions: &[DecisionReply]) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let Ok(decisions_json) = serde_json::to_string(decisions) else {
            return;
        };
        let id = self.game_id.clone();
        self.block_on_store(async move {
            let _ = store.save_interactive_decisions(&id, &decisions_json).await;
        });
    }

    fn set_replay_progress(&self, done: usize) {
        let mut state = self.state.lock();
        if state.status == "replaying" {
            state.replay_progress = Some(ReplayProgress { done });
        }
    }

    fn game_view(&self, state: &InteractiveGameState) -> InteractiveGameView {
        let pending = state.pending.as_ref().map(PendingDecisionView::summary);
        let summary = state.summary.clone();
        InteractiveGameView {
            game_id: self.game_id.clone(),
            status: state.status.clone(),
            turn: state.turn,
            active_player: state.active_player,
            priority_player: state.priority_player,
            phase: state.phase.clone(),
            step: state.step.clone(),
            players: self.seats.clone(),
            pending,
            winner_seat: summary.as_ref().and_then(|summary| summary.winner_seat),
            winner_name: summary.as_ref().and_then(|summary| summary.winner_name.clone()),
            reason: state.reason.clone(),
            error: state.error.clone(),
            summary,
        }
    }

    fn publish_pending(&self, game: &GameState, pending: PendingDecisionView) -> std::sync::mpsc::Receiver<DecisionReply> {
        let (tx, rx) = std::sync::mpsc::channel();
        let views = build_views(game, &self.seats);
        {
            let mut state = self.state.lock();
            if self.stop.load(Ordering::SeqCst) {
                return rx;
            }
            state.status = "running".to_string();
            state.replay_progress = None;
            state.turn = game.turn.turn_number;
            state.active_player = game.turn.active_player.index();
            state.priority_player = game.turn.priority_player.map(PlayerId::index);
            state.phase = game.turn.phase.name().to_string();
            state.step = game.turn.step.map(|step| step.name().to_string());
            state.pending = Some(pending);
            state.pending_reply = Some(tx);
            state.views = views;
            state.summary = None;
            state.reason = None;
            state.error = None;
        }
        self.bump();
        rx
    }

    fn finish(&self, summary: GameSummary, views: Vec<SeatGameView>) {
        let offset = views.first().map(|view| view.turn).unwrap_or(summary.turns);
        let active_player = views.first().map(|view| view.active_player).unwrap_or(0);
        let priority_player = views.first().and_then(|view| view.priority_player);
        let phase = views
            .first()
            .map(|view| view.phase.clone())
            .unwrap_or_else(|| "complete".to_string());
        let step = views.first().and_then(|view| view.step.clone());
        let error = if summary.status == "aborted" {
            summary.reason.clone()
        } else {
            None
        };
        {
            let mut state = self.state.lock();
            state.status = summary.status.clone();
            state.turn = offset;
            state.active_player = active_player;
            state.priority_player = priority_player;
            state.phase = phase;
            state.step = step;
            state.pending = None;
            state.pending_reply = None;
            state.views = views;
            state.reason = summary.reason.clone();
            state.error = error;
            state.summary = Some(summary.clone());
            state.replay_progress = None;
        }
        self.bump();
        let summary_json = serde_json::to_string(&summary).ok();
        let error = (summary.status == "aborted").then_some(summary.reason.clone()).flatten();
        self.persist_status(&summary.status, summary_json.as_deref(), error.as_deref());
    }

    fn finish_aborted(&self, error: String) {
        let mut state = self.state.lock();
        if self.stop.load(Ordering::SeqCst) {
            return;
        }
        state.status = "aborted".to_string();
        state.reason = Some(error.clone());
        state.error = Some(error.clone());
        state.pending = None;
        state.pending_reply = None;
        state.replay_progress = None;
        drop(state);
        self.persist_status("aborted", None, Some(&error));
        self.bump();
    }
}

fn build_seats(setup: &InteractiveGameSetup) -> Vec<InteractiveSeat> {
    setup
        .decks
        .iter()
        .enumerate()
        .map(|(seat, deck)| InteractiveSeat {
            seat,
            name: setup.player_names[seat].clone(),
            controller: setup.controllers[seat],
            deck_name: deck.name.clone(),
            commander: deck.commander.iter().map(|entry| entry.name.clone()).collect(),
            source: deck.source.clone(),
        })
        .collect()
}

fn run_game_thread(
    shared: Arc<GameShared>,
    catalog: Arc<RwLock<CardCatalog>>,
    setup: GameSetup,
    controllers: Vec<SeatController>,
    replay_decisions: Vec<DecisionReply>,
) -> Result<(), String> {
    let mut game = prepare_shared_commander_game(&catalog, &setup)?;
    let player_names = setup.resolved_player_names();
    let max_turns = setup.max_turns.max(1);
    let mut decision_maker = InteractiveDecisionMaker {
        shared: shared.clone(),
        controllers,
        policy: BasicCommanderPolicy::new(),
        next_request: 1,
        replay: replay_decisions.into(),
        replay_done: 0,
        committed: Vec::new(),
        pending_commit: None,
    };
    let mut combat = CombatState::default();
    let mut trigger_queue = TriggerQueue::new();
    let mut turns_played = 0;

    let result = loop {
        if shared.stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        if turns_played >= max_turns {
            break Err(format!("turn limit reached ({max_turns})"));
        }
        turns_played += 1;
        let active_turn = game.turn.turn_number;

        let outcome = execute_turn_with(&mut game, &mut combat, &mut trigger_queue, &mut decision_maker);
        {
            let mut log = shared.log.lock();
            collect_turn_events(&game, active_turn, &mut log);
        }
        match outcome {
            Ok(ExecutionProgress::Complete(())) => {
                if shared.stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
                game.next_turn();
            }
            Ok(ExecutionProgress::GameOver(result)) => break Ok(result),
            Ok(ExecutionProgress::Pending(prompt)) => break Err(format!("unexpected pending decision: {prompt:?}")),
            Err(error) => break Err(format!("engine error: {error}")),
        }
    };

    if shared.stop.load(Ordering::SeqCst) {
        return Ok(());
    }
    if result.is_ok() {
        decision_maker.commit_pending_reply();
    }
    let event_count = shared.log.lock().len() as u32;
    let summary = summarize_game(&game, &player_names, turns_played, result, event_count);
    let views = build_views(&game, &shared.seats);
    shared.finish(summary, views);
    Ok(())
}

struct InteractiveDecisionMaker {
    shared: Arc<GameShared>,
    controllers: Vec<SeatController>,
    policy: BasicCommanderPolicy,
    next_request: u64,
    replay: VecDeque<DecisionReply>,
    replay_done: usize,
    committed: Vec<DecisionReply>,
    pending_commit: Option<DecisionReply>,
}

impl InteractiveDecisionMaker {
    fn uses_policy(&self, player: PlayerId) -> bool {
        self.shared.stop.load(Ordering::SeqCst) || !matches!(self.controllers.get(player.index()), Some(SeatController::Human))
    }

    fn commit_pending_reply(&mut self) {
        let Some(reply) = self.pending_commit.take() else {
            return;
        };
        self.committed.push(reply);
        self.shared.persist_decisions(&self.committed);
    }

    fn ask(&mut self, game: &GameState, player: PlayerId, decision: DecisionView) -> Option<DecisionReply> {
        if self.shared.stop.load(Ordering::SeqCst) {
            return None;
        }
        let request_id = format!("req_{}", self.next_request);
        self.next_request += 1;
        if let Some(reply) = self.replay.pop_front() {
            self.replay_done += 1;
            self.shared.set_replay_progress(self.replay_done);
            self.committed.push(reply.clone());
            return Some(reply);
        }
        self.commit_pending_reply();
        let view = PendingDecisionView {
            request_id,
            player: player.index(),
            player_name: super::view::player_name(game, player),
            decision,
        };
        let rx = self.shared.publish_pending(game, view);
        match rx.recv() {
            Ok(reply) => {
                self.pending_commit = Some(reply.clone());
                Some(reply)
            }
            Err(_) => {
                self.shared.stop.store(true, Ordering::SeqCst);
                None
            }
        }
    }
}

impl DecisionMaker for InteractiveDecisionMaker {
    fn decide_boolean(&mut self, game: &GameState, ctx: &BooleanContext) -> bool {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_boolean(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::boolean(game, ctx)) {
            Some(DecisionReply::Boolean(value)) => value,
            _ => self.policy.decide_boolean(game, ctx),
        }
    }

    fn decide_number(&mut self, game: &GameState, ctx: &NumberContext) -> u32 {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_number(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::number(game, ctx)) {
            Some(DecisionReply::Number(value)) => value,
            _ => self.policy.decide_number(game, ctx),
        }
    }

    fn decide_text(&mut self, game: &GameState, ctx: &TextInputContext) -> String {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_text(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::text_input(game, ctx)) {
            Some(DecisionReply::Text(value)) => value,
            _ => self.policy.decide_text(game, ctx),
        }
    }

    fn decide_objects(&mut self, game: &GameState, ctx: &SelectObjectsContext) -> Vec<ironsmith::ObjectId> {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_objects(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::select_objects(game, ctx)) {
            Some(DecisionReply::Objects(ids)) => ids.into_iter().map(ironsmith::ObjectId::from_raw).collect(),
            _ => self.policy.decide_objects(game, ctx),
        }
    }

    fn decide_options(&mut self, game: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_options(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::select_options(game, ctx)) {
            Some(DecisionReply::Options(options)) => options,
            _ => self.policy.decide_options(game, ctx),
        }
    }

    fn decide_mana_payment(&mut self, game: &GameState, ctx: &ManaPaymentContext) -> ManaPaymentResponse {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_mana_payment(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::mana_payment(game, ctx)) {
            Some(DecisionReply::ManaPayment(input)) => match input.action {
                ManaPaymentAction::Confirm => ManaPaymentResponse::Confirm {
                    plan_id: ctx.plan.id,
                    request_hash: ctx.plan.request_hash,
                },
                ManaPaymentAction::Cancel => ManaPaymentResponse::Cancel,
                ManaPaymentAction::Activate => match (input.source, input.ability_index) {
                    (Some(source), Some(ability_index)) => ManaPaymentResponse::Activate {
                        source: ironsmith::ObjectId::from_raw(source),
                        ability_index,
                    },
                    _ => ManaPaymentResponse::Cancel,
                },
            },
            _ => self.policy.decide_mana_payment(game, ctx),
        }
    }

    fn decide_order(&mut self, game: &GameState, ctx: &OrderContext) -> Vec<ironsmith::ObjectId> {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_order(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::order(game, ctx)) {
            Some(DecisionReply::Objects(ids)) => ids.into_iter().map(ironsmith::ObjectId::from_raw).collect(),
            _ => self.policy.decide_order(game, ctx),
        }
    }

    fn decide_attackers(&mut self, game: &GameState, ctx: &AttackersContext) -> Vec<AttackerDeclaration> {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_attackers(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::attackers(game, ctx)) {
            Some(reply) => decision_reply_to_attackers(reply).unwrap_or_else(|| self.policy.decide_attackers(game, ctx)),
            None => self.policy.decide_attackers(game, ctx),
        }
    }

    fn decide_blockers(&mut self, game: &GameState, ctx: &BlockersContext) -> Vec<BlockerDeclaration> {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_blockers(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::blockers(game, ctx)) {
            Some(reply) => decision_reply_to_blockers(reply).unwrap_or_else(|| self.policy.decide_blockers(game, ctx)),
            None => self.policy.decide_blockers(game, ctx),
        }
    }

    fn decide_distribute(&mut self, game: &GameState, ctx: &DistributeContext) -> Vec<(Target, u32)> {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_distribute(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::distribute(game, ctx)) {
            Some(reply) => decision_reply_to_distribution(reply).unwrap_or_else(|| self.policy.decide_distribute(game, ctx)),
            None => self.policy.decide_distribute(game, ctx),
        }
    }

    fn decide_colors(&mut self, game: &GameState, ctx: &ColorsContext) -> Vec<ironsmith::color::Color> {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_colors(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::colors(game, ctx)) {
            Some(DecisionReply::Colors(names)) => {
                let colors: Vec<_> = names
                    .iter()
                    .filter_map(|name| ironsmith::color::Color::from_mana_code_or_name(name))
                    .collect();
                if colors.len() == names.len() {
                    colors
                } else {
                    self.policy.decide_colors(game, ctx)
                }
            }
            _ => self.policy.decide_colors(game, ctx),
        }
    }

    fn decide_counters(&mut self, game: &GameState, ctx: &CountersContext) -> Vec<(CounterType, u32)> {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_counters(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::counters(game, ctx)) {
            Some(DecisionReply::Counters(allocations)) => {
                let mut result = Vec::new();
                for allocation in allocations {
                    if let Some((counter, _)) = ctx.available_counters.get(allocation.index) {
                        result.push((*counter, allocation.count));
                    }
                }
                result
            }
            _ => self.policy.decide_counters(game, ctx),
        }
    }

    fn decide_partition(&mut self, game: &GameState, ctx: &PartitionContext) -> Vec<ironsmith::ObjectId> {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_partition(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::partition(game, ctx)) {
            Some(DecisionReply::Partition(ids)) => ids.into_iter().map(ironsmith::ObjectId::from_raw).collect(),
            _ => self.policy.decide_partition(game, ctx),
        }
    }

    fn decide_proliferate(&mut self, game: &GameState, ctx: &ProliferateContext) -> ironsmith::decisions::ProliferateResponse {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_proliferate(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::proliferate(game, ctx)) {
            Some(reply) => decision_reply_to_proliferate(reply).unwrap_or_default(),
            None => self.policy.decide_proliferate(game, ctx),
        }
    }

    fn decide_priority(&mut self, game: &GameState, ctx: &PriorityContext) -> LegalAction {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_priority(game, ctx);
        }
        if ctx.actions.iter().all(is_trivial_priority_action) {
            return LegalAction::PassPriority;
        }
        match self.ask(game, ctx.player, DecisionView::priority(game, ctx)) {
            Some(DecisionReply::Priority(index)) => ctx.actions.get(index).cloned().unwrap_or(LegalAction::PassPriority),
            _ => self.policy.decide_priority(game, ctx),
        }
    }

    fn decide_targets(&mut self, game: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        if self.uses_policy(ctx.player) {
            return self.policy.decide_targets(game, ctx);
        }
        match self.ask(game, ctx.player, DecisionView::targets(game, ctx)) {
            Some(reply) => decision_reply_to_targets(reply).unwrap_or_else(|| self.policy.decide_targets(game, ctx)),
            None => self.policy.decide_targets(game, ctx),
        }
    }
}

fn is_trivial_priority_action(action: &LegalAction) -> bool {
    match action {
        LegalAction::PassPriority | LegalAction::ActivateManaAbility { .. } => true,
        LegalAction::KeepOpeningHand
        | LegalAction::TakeMulligan
        | LegalAction::ChoosePregameTeammate { .. }
        | LegalAction::ContinuePregame
        | LegalAction::BeginGame
        | LegalAction::UsePregameAction { .. }
        | LegalAction::CastSpell { .. }
        | LegalAction::ActivateAbility { .. }
        | LegalAction::PlayLand { .. }
        | LegalAction::PlayLandBackFace { .. }
        | LegalAction::TurnFaceUp { .. }
        | LegalAction::SpecialAction(_)
        | LegalAction::OpenExiledCardForPlay { .. }
        | LegalAction::CastExiledCardFaceDown { .. }
        | LegalAction::ShortcutLoop => false,
    }
}

fn build_views(game: &GameState, seats: &[InteractiveSeat]) -> Vec<SeatGameView> {
    seats
        .iter()
        .map(|seat| build_seat_game_view(game, PlayerId::from_index(seat.seat as u8)))
        .collect()
}

fn panic_payload(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        return (*message).to_string();
    }
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }
    "unknown panic payload".to_string()
}
