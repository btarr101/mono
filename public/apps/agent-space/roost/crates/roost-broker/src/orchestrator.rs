use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use chrono::Utc;
use roost_core::prelude::*;
use roost_store::prelude::*;
use serde::Serialize;
use tokio::{
    sync::broadcast,
    time::{Instant, sleep},
};

use crate::{BrokerError, thread_host::*};

#[derive(Clone, Debug, Serialize)]
pub struct ManagedAgentStatus {
    pub id: String,
    pub display_name: String,
    pub role: Option<String>,
    pub profile: Option<String>,
    pub model: Option<String>,
    pub workspace: String,
    pub thread_id: Option<String>,
    pub runtime: AgentRuntime,
    pub queue_depth: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AgentRuntime {
    Unbound,
    Starting,
    Idle,
    Dispatching { batch_id: i64 },
    Busy { batch_id: Option<i64>, turn_id: Option<String> },
    Stopped,
    Error { message: String },
}

impl AgentRuntime {
    fn is_stopped(&self) -> bool {
        match self {
            Self::Stopped => true,
            Self::Unbound
            | Self::Starting
            | Self::Idle
            | Self::Dispatching { .. }
            | Self::Busy { .. }
            | Self::Error { .. } => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CreateAgent {
    pub id: String,
    pub display_name: Option<String>,
    pub role: Option<String>,
    pub instructions: Option<String>,
    pub workspace: Option<String>,
    pub profile: Option<String>,
    pub model: Option<String>,
    pub autostart: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct NotifyResult {
    pub accepted: bool,
    pub notification_id: i64,
    pub duplicate: bool,
    pub queue_depth: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct ActorIdentity {
    pub agent_id: String,
    pub role: Option<String>,
}

#[derive(Clone)]
pub struct AgentOrchestrator {
    store: Arc<SqliteStore>,
    roles_dir: PathBuf,
    host: Arc<dyn ThreadHost>,
    runtime: Arc<Mutex<HashMap<String, AgentRuntime>>>,
    events: broadcast::Sender<()>,
    dispatch: Arc<tokio::sync::Mutex<()>>,
}

fn now() -> String { Utc::now().to_rfc3339() }

fn validate_len(field: &'static str, value: &str, max: usize) -> Result<(), CoreError> {
    if value.len() > max {
        return Err(CoreError::FieldTooLong {
            field,
            bytes: value.len(),
            max,
        });
    }
    Ok(())
}

fn validate_non_empty(field: &'static str, value: &str, max: usize) -> Result<(), CoreError> {
    if value.trim().is_empty() {
        return Err(CoreError::EmptyField(field));
    }
    validate_len(field, value, max)
}

fn validate_optional(field: &'static str, value: Option<&str>, max: usize) -> Result<(), CoreError> {
    if let Some(value) = value {
        validate_len(field, value, max)?;
    }
    Ok(())
}

fn default_agent_charter(id: &str) -> String {
    format!(
        "You are the agent `{id}` in a multi-agent workspace.\n\n\
         Roost wakes you by sending a new prompt into this thread when something needs attention.\n\
         Handle the notification with your tools, then finish your turn. Do not poll or sleep; \
         idle is normal and Roost will wake you again."
    )
}

fn compose_initial_prompt(agent: &Agent) -> String {
    let role = agent.role.as_deref().unwrap_or("agent");
    format!(
        "You are the agent `{}` (role: {role}) in this workspace.\n\n\
         Roost wakes you by sending a new prompt into this thread when something needs attention. \
         Handle the notification with your tools, then finish your turn. Do not poll or sleep; \
         idle is normal and Roost will wake you again. Tools attribute your actions using this \
         thread's agent identity.",
        agent.id
    )
}

fn compose_batch_prompt(batch: &DeliveryBatch, notifications: &[Notification]) -> String {
    let mut prompt = format!(
        "[roost] {} pending notification(s) (batch {})\n",
        notifications.len(),
        batch.id
    );
    for (index, note) in notifications.iter().enumerate() {
        prompt.push_str(&format!(
            "\n{}. [{}] {}\n   {}\n",
            index + 1,
            note.source,
            note.title.trim(),
            note.body.trim().replace('\n', "\n   ")
        ));
    }
    prompt.push_str("\nHandle what needs action, then end your turn.");
    prompt
}

impl AgentOrchestrator {
    pub fn new(store: Arc<SqliteStore>, roles_dir: PathBuf, host: Arc<dyn ThreadHost>) -> Self {
        let runtime = store
            .list_agents()
            .map(|agents| {
                agents
                    .into_iter()
                    .map(|agent| {
                        let state = if agent.zed_thread_id.is_some() {
                            AgentRuntime::Idle
                        } else {
                            AgentRuntime::Unbound
                        };
                        (agent.id, state)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            store,
            roles_dir,
            host,
            runtime: Arc::new(Mutex::new(runtime)),
            events: broadcast::channel(64).0,
            dispatch: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<()> { self.events.subscribe() }

    fn emit(&self) { let _ = self.events.send(()); }

    fn lock_runtime(&self) -> MutexGuard<'_, HashMap<String, AgentRuntime>> {
        self.runtime.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn runtime_of(&self, agent: &Agent) -> AgentRuntime {
        self.lock_runtime().get(&agent.id).cloned().unwrap_or_else(|| {
            if agent.zed_thread_id.is_some() {
                AgentRuntime::Idle
            } else {
                AgentRuntime::Unbound
            }
        })
    }

    fn require_agent(&self, id: &str) -> Result<Agent, BrokerError> {
        self.store
            .find_agent(id)?
            .ok_or_else(|| BrokerError::UnknownAgent(id.to_owned()))
    }

    fn status_of(&self, agent: &Agent) -> Result<ManagedAgentStatus, BrokerError> {
        Ok(ManagedAgentStatus {
            id: agent.id.clone(),
            display_name: agent.display_name.clone(),
            role: agent.role.clone(),
            profile: agent.profile.clone(),
            model: agent.model.clone(),
            workspace: agent.workspace.clone(),
            thread_id: agent.zed_thread_id.clone(),
            runtime: self.runtime_of(agent),
            queue_depth: self.store.queue_depth(&agent.id)?,
        })
    }

    pub fn status(&self, id: &str) -> Result<ManagedAgentStatus, BrokerError> {
        let agent = self.require_agent(id)?;
        self.status_of(&agent)
    }

    pub fn statuses(&self) -> Result<Vec<ManagedAgentStatus>, BrokerError> {
        let agents = self.store.list_agents()?;
        agents.iter().map(|agent| self.status_of(agent)).collect()
    }

    pub async fn create_agent(&self, request: CreateAgent) -> Result<ManagedAgentStatus, BrokerError> {
        let id = AgentId::parse(&request.id)?;
        if self.store.find_agent(id.as_str())?.is_some() {
            return Err(BrokerError::AgentExists(id.as_str().to_owned()));
        }
        let display_name = request.display_name.unwrap_or_else(|| id.as_str().to_owned());
        validate_non_empty("display_name", &display_name, MAX_AGENT_FIELD_BYTES)?;
        let role = match request.role {
            Some(role) => Some(RoleName::parse(&role)?.as_str().to_owned()),
            None => None,
        };
        if let Some(instructions) = request.instructions.as_deref() {
            validate_len("instructions", instructions, MAX_AGENT_INSTRUCTIONS_BYTES)?;
        }
        let workspace = request.workspace.unwrap_or_else(|| ".".to_owned());
        validate_non_empty("workspace", &workspace, MAX_AGENT_FIELD_BYTES)?;
        validate_optional("profile", request.profile.as_deref(), MAX_AGENT_FIELD_BYTES)?;
        validate_optional("model", request.model.as_deref(), MAX_AGENT_FIELD_BYTES)?;

        let agent = self
            .store
            .insert_agent(
                &NewAgent {
                    id: id.as_str().to_owned(),
                    display_name,
                    role,
                    instructions: request.instructions,
                    workspace,
                    profile: request.profile,
                    model: request.model,
                    autostart: request.autostart,
                },
                &now(),
            )
            .map_err(|error| match error {
                roost_store::StoreError::RoleInUse(message) => BrokerError::RoleInUse(message),
                other => BrokerError::Store(other),
            })?;
        self.lock_runtime().insert(agent.id.clone(), AgentRuntime::Unbound);
        self.emit();
        if request.autostart {
            let _ = self.start_agent(&agent.id).await;
        }
        self.status(&agent.id)
    }

    pub async fn start_agent(&self, id: &str) -> Result<ManagedAgentStatus, BrokerError> {
        let agent = self.require_agent(id)?;
        let _guard = self.dispatch.lock().await;
        {
            let mut runtime = self.lock_runtime();
            match runtime.get(id).cloned() {
                Some(AgentRuntime::Stopped | AgentRuntime::Error { .. }) | None => {
                    let state = if agent.zed_thread_id.is_some() {
                        AgentRuntime::Idle
                    } else {
                        AgentRuntime::Unbound
                    };
                    runtime.insert(id.to_owned(), state);
                }
                Some(
                    AgentRuntime::Busy { .. }
                    | AgentRuntime::Dispatching { .. }
                    | AgentRuntime::Starting
                    | AgentRuntime::Idle
                    | AgentRuntime::Unbound,
                ) => {}
            }
        }
        if agent.zed_thread_id.is_none() {
            self.create_thread_for_agent(&agent, None).await?;
        }
        self.dispatch_agent_locked(id).await?;
        self.status(id)
    }

    pub fn stop_agent(&self, id: &str) -> Result<ManagedAgentStatus, BrokerError> {
        let agent = self.require_agent(id)?;
        self.lock_runtime().insert(id.to_owned(), AgentRuntime::Stopped);
        self.emit();
        self.status_of(&agent)
    }

    pub fn remove_agent(&self, id: &str) -> Result<bool, BrokerError> {
        let removed = self.store.delete_agent(id)?;
        self.lock_runtime().remove(id);
        if removed {
            self.emit();
        }
        Ok(removed)
    }

    pub async fn notify(&self, mut notification: NewNotification) -> Result<NotifyResult, BrokerError> {
        let agent = self.resolve_agent(&notification.agent_id)?;
        notification.agent_id = agent.id.clone();
        validate_agent_notification(&notification, &agent)?;
        let (note, duplicate) = self.store.insert_notification(&notification, &now())?;
        self.emit();
        if !duplicate {
            let _ = self.dispatch_agent(&agent.id).await;
        }
        Ok(NotifyResult {
            accepted: true,
            notification_id: note.id,
            duplicate,
            queue_depth: self.store.queue_depth(&agent.id)?,
        })
    }

    /// Resolves a notification recipient by agent id or by its one-to-one role.
    pub fn resolve_agent(&self, recipient: &str) -> Result<Agent, BrokerError> {
        if let Some(agent) = self.store.find_agent(recipient)? {
            return Ok(agent);
        }
        if let Some(agent) = self.store.find_agent_by_role(recipient)? {
            return Ok(agent);
        }
        Err(BrokerError::UnknownAgent(recipient.to_owned()))
    }

    pub async fn dispatch_agent(&self, id: &str) -> Result<(), BrokerError> {
        let _guard = self.dispatch.lock().await;
        self.dispatch_agent_locked(id).await
    }

    async fn dispatch_agent_locked(&self, id: &str) -> Result<(), BrokerError> {
        let agent = self.require_agent(id)?;
        let current = self.runtime_of(&agent);
        match current {
            AgentRuntime::Stopped | AgentRuntime::Busy { .. } | AgentRuntime::Dispatching { .. } | AgentRuntime::Starting => {
                return Ok(());
            }
            AgentRuntime::Error { .. } | AgentRuntime::Idle | AgentRuntime::Unbound => {}
        }
        if let AgentRuntime::Error { .. } = current {
            self.lock_runtime().insert(id.to_owned(), AgentRuntime::Idle);
        }

        let batch = match self.store.pending_batch(id)? {
            Some(batch) => Some(batch),
            None => self.create_next_batch(id)?,
        };
        let Some((batch, notifications)) = batch else {
            self.lock_runtime().insert(id.to_owned(), AgentRuntime::Idle);
            self.emit();
            return Ok(());
        };

        if agent.zed_thread_id.is_none() {
            self.create_thread_for_agent(&agent, Some((&batch, notifications.as_slice())))
                .await?;
            return Ok(());
        }
        let Some(thread_id) = agent.zed_thread_id.as_deref() else {
            return Ok(());
        };

        self.lock_runtime()
            .insert(id.to_owned(), AgentRuntime::Dispatching { batch_id: batch.id });
        self.emit();

        let prompt = compose_batch_prompt(&batch, &notifications);
        match self
            .host
            .prompt(
                thread_id,
                PromptRequest {
                    text: prompt,
                    client_request_id: batch.id.to_string(),
                    interrupt: false,
                },
            )
            .await
        {
            Ok(PromptOutcome::Accepted { turn_id }) => {
                self.store.mark_batch_dispatched(batch.id, turn_id.as_deref(), &now())?;
                self.lock_runtime().insert(
                    id.to_owned(),
                    AgentRuntime::Busy {
                        batch_id: Some(batch.id),
                        turn_id,
                    },
                );
                self.emit();
                Ok(())
            }
            Ok(PromptOutcome::Busy) => {
                // The thread API rejected our stale view; keep the pending batch
                // and let the next idle/turn event retry it.
                self.lock_runtime().insert(id.to_owned(), AgentRuntime::Idle);
                self.emit();
                Ok(())
            }
            Err(ThreadHostError::NotFound(thread_id)) => {
                self.store.set_agent_thread(&agent.id, None, &now())?;
                self.lock_runtime().insert(id.to_owned(), AgentRuntime::Unbound);
                self.emit();
                Err(BrokerError::ThreadHost(ThreadHostError::NotFound(thread_id)))
            }
            Err(error) => {
                self.lock_runtime().insert(
                    id.to_owned(),
                    AgentRuntime::Error {
                        message: error.to_string(),
                    },
                );
                self.emit();
                Err(error.into())
            }
        }
    }

    async fn create_thread_for_agent(
        &self,
        agent: &Agent,
        batch: Option<(&DeliveryBatch, &[Notification])>,
    ) -> Result<(), BrokerError> {
        let instructions = self.agent_instructions(agent);
        let initial_prompt = match batch {
            Some((batch, notifications)) => {
                format!(
                    "{}\n\n{}",
                    compose_initial_prompt(agent),
                    compose_batch_prompt(batch, notifications)
                )
            }
            None => compose_initial_prompt(agent),
        };
        self.lock_runtime().insert(agent.id.clone(), AgentRuntime::Starting);
        self.emit();
        match self
            .host
            .create_thread(CreateThreadRequest {
                workspace: agent.workspace.clone(),
                title: agent.display_name.clone(),
                profile: agent.profile.clone(),
                model: agent.model.clone(),
                instructions: Some(instructions),
                initial_prompt: Some(initial_prompt),
            })
            .await
        {
            Ok(created) => {
                let now = now();
                self.store.set_agent_thread(&agent.id, Some(&created.thread_id), &now)?;
                match created.state {
                    ThreadState::Running | ThreadState::AwaitingConfirmation => {
                        if let Some((batch, _)) = batch {
                            self.store.mark_batch_dispatched(batch.id, None, &now)?;
                        }
                        self.lock_runtime().insert(
                            agent.id.clone(),
                            AgentRuntime::Busy {
                                batch_id: batch.map(|(batch, _)| batch.id),
                                turn_id: None,
                            },
                        );
                    }
                    ThreadState::Idle => {
                        self.lock_runtime().insert(agent.id.clone(), AgentRuntime::Idle);
                    }
                    ThreadState::Failed | ThreadState::Closed => {
                        self.lock_runtime().insert(
                            agent.id.clone(),
                            AgentRuntime::Error {
                                message: "thread was created in a failed state".to_owned(),
                            },
                        );
                    }
                }
                self.emit();
                Ok(())
            }
            Err(error) => {
                self.lock_runtime().insert(
                    agent.id.clone(),
                    AgentRuntime::Error {
                        message: error.to_string(),
                    },
                );
                self.emit();
                Err(error.into())
            }
        }
    }

    fn create_next_batch(&self, agent_id: &str) -> Result<Option<(DeliveryBatch, Vec<Notification>)>, BrokerError> {
        let candidates = self.store.unbatched_notifications(agent_id, 200)?;
        let candidates: Vec<Notification> = candidates
            .into_iter()
            .filter(|note| note.attempts < MAX_NOTIFICATION_ATTEMPTS)
            .collect();
        if candidates.is_empty() {
            return Ok(None);
        }

        let mut groups: Vec<Vec<Notification>> = Vec::new();
        let mut group_by_key: HashMap<String, usize> = HashMap::new();
        for note in candidates {
            if let Some(key) = note.coalesce_key.clone() {
                if let Some(&index) = group_by_key.get(&key) {
                    groups[index].push(note);
                    continue;
                }
                group_by_key.insert(key, groups.len());
            }
            groups.push(vec![note]);
        }

        let mut rendered_ids = Vec::new();
        let mut consumed_ids = Vec::new();
        let mut rendered_count = 0usize;
        let mut total_bytes = 0usize;
        for group in groups {
            let Some(latest) = group.last() else {
                continue;
            };
            if rendered_count >= MAX_BATCH_ITEMS {
                break;
            }
            let item_bytes = latest.title.len() + latest.body.len() + 32;
            if rendered_count > 0 && total_bytes + item_bytes > MAX_BATCH_BODY_BYTES {
                break;
            }
            rendered_ids.push(latest.id);
            consumed_ids.extend(group.iter().map(|note| note.id));
            rendered_count += 1;
            total_bytes += item_bytes;
        }
        if rendered_ids.is_empty() {
            return Ok(None);
        }
        let batch = self.store.create_batch(agent_id, &rendered_ids, &consumed_ids, &now())?;
        let notifications = self.store.batch_notifications(batch.id)?;
        Ok(Some((batch, notifications)))
    }

    pub async fn reconcile(&self) -> Result<(), BrokerError> {
        for agent in self.store.list_agents()? {
            self.reconcile_agent(agent).await?;
        }
        Ok(())
    }

    async fn reconcile_agent(&self, agent: Agent) -> Result<(), BrokerError> {
        let stopped = self.runtime_of(&agent).is_stopped();
        let Some(thread_id) = agent.zed_thread_id.clone() else {
            if !stopped {
                let has_queue = self.store.queue_depth(&agent.id)? > 0;
                if has_queue {
                    self.set_runtime(&agent.id, AgentRuntime::Idle);
                    let _ = self.dispatch_agent(&agent.id).await;
                } else if agent.autostart {
                    let _ = self.start_agent(&agent.id).await;
                }
            }
            return Ok(());
        };

        match self.host.thread_state(&thread_id).await {
            Ok(info) => match info.state {
                ThreadState::Idle => {
                    {
                        let _guard = self.dispatch.lock().await;
                        if let Some(batch) = self.store.in_flight_batch(&agent.id)? {
                            self.store.complete_batch(batch.id, &now())?;
                        }
                        if !stopped {
                            self.set_runtime(&agent.id, AgentRuntime::Idle);
                        }
                    }
                    if !stopped {
                        let _ = self.dispatch_agent(&agent.id).await;
                    }
                }
                ThreadState::Running | ThreadState::AwaitingConfirmation => {
                    if !stopped {
                        let batch_id = self.store.in_flight_batch(&agent.id)?.map(|batch| batch.id);
                        self.set_runtime(
                            &agent.id,
                            AgentRuntime::Busy {
                                batch_id,
                                turn_id: info.turn_id,
                            },
                        );
                    }
                }
                ThreadState::Failed => {
                    if !stopped {
                        self.fail_thread_turn(&thread_id, "thread failed")?;
                    }
                }
                ThreadState::Closed => {
                    if stopped {
                        self.store.set_agent_thread(&agent.id, None, &now())?;
                        return Ok(());
                    }
                    self.close_thread(&thread_id)?;
                    if agent.autostart {
                        let _ = self.start_agent(&agent.id).await;
                    } else if self.store.queue_depth(&agent.id)? > 0 {
                        let _ = self.dispatch_agent(&agent.id).await;
                    }
                }
            },
            Err(ThreadHostError::NotFound(_)) => {
                self.store.set_agent_thread(&agent.id, None, &now())?;
                if stopped {
                    return Ok(());
                }
                self.set_runtime(&agent.id, AgentRuntime::Unbound);
                if agent.autostart {
                    let _ = self.start_agent(&agent.id).await;
                } else if self.store.queue_depth(&agent.id)? > 0 {
                    let _ = self.dispatch_agent(&agent.id).await;
                }
            }
            Err(error) => {
                if !stopped {
                    self.set_runtime(
                        &agent.id,
                        AgentRuntime::Error {
                            message: error.to_string(),
                        },
                    );
                }
            }
        }
        Ok(())
    }

    fn set_runtime(&self, agent_id: &str, state: AgentRuntime) {
        let changed = {
            let mut runtime = self.lock_runtime();
            if runtime.get(agent_id) == Some(&state) {
                false
            } else {
                runtime.insert(agent_id.to_owned(), state);
                true
            }
        };
        if changed {
            self.emit();
        }
    }

    /// Polls Zed thread lifecycle events and reconciles derived state. Runs for
    /// the lifetime of the plugin so turns completing in Zed wake queued batches.
    pub async fn run_driver(self: Arc<Self>, poll_interval: Duration) {
        let host = self.host.clone();
        let mut cursor: Option<u64> = None;
        let mut last_reconcile: Option<Instant> = None;
        let mut logged_offline = false;
        let mut skip_idle = HashSet::new();

        loop {
            if cursor.is_none() {
                match host.events(u64::MAX).await {
                    Ok(page) => {
                        cursor = Some(page.last_sequence);
                        last_reconcile = None;
                        if logged_offline {
                            eprintln!("roost: Zed Agent Thread API available");
                            logged_offline = false;
                        }
                    }
                    Err(error) => {
                        if !logged_offline {
                            eprintln!("roost: Zed Agent Thread API unavailable: {error}");
                            logged_offline = true;
                        }
                        sleep(poll_interval).await;
                        continue;
                    }
                }
            }

            if last_reconcile.is_none_or(|at| at.elapsed() >= Duration::from_secs(5)) {
                if let Err(error) = self.reconcile().await {
                    eprintln!("roost: thread driver reconcile failed: {error}");
                }
                last_reconcile = Some(Instant::now());
            }

            match host.events(cursor.unwrap_or_default()).await {
                Ok(page) => {
                    if logged_offline {
                        eprintln!("roost: Zed Agent Thread API available");
                        logged_offline = false;
                    }
                    if page.resync_required {
                        cursor = Some(page.last_sequence);
                        if let Err(error) = self.reconcile().await {
                            eprintln!("roost: thread driver resync failed: {error}");
                        }
                    } else {
                        let handled = page.events.len();
                        for envelope in page.events {
                            let current = cursor.unwrap_or_default().max(envelope.sequence);
                            cursor = Some(current);
                            match &envelope.event {
                                ThreadEvent::TurnCompleted { thread_id, .. }
                                | ThreadEvent::TurnFailed { thread_id, .. } => {
                                    skip_idle.insert(thread_id.clone());
                                }
                                // Zed emits turn.completed and then a trailing
                                // state_changed(idle) for the same turn. Handling
                                // that idle event would complete a follow-up batch
                                // that turn.completed just dispatched.
                                ThreadEvent::StateChanged {
                                    thread_id,
                                    state: ThreadState::Idle,
                                } if skip_idle.remove(thread_id) => continue,
                                ThreadEvent::StateChanged { thread_id, .. }
                                | ThreadEvent::ThreadClosed { thread_id } => {
                                    skip_idle.remove(thread_id);
                                }
                            }
                            if let Err(error) = self.handle_thread_event(envelope.event).await {
                                eprintln!("roost: handling thread event failed: {error}");
                            }
                        }
                        if handled == 0 {
                            cursor = Some(cursor.unwrap_or_default().max(page.last_sequence));
                        }
                    }
                }
                Err(error) => {
                    if !logged_offline {
                        eprintln!("roost: Zed Agent Thread API unavailable: {error}");
                        logged_offline = true;
                    }
                }
            }
            sleep(poll_interval).await;
        }
    }

    pub async fn handle_thread_event(&self, event: ThreadEvent) -> Result<(), BrokerError> {
        match event {
            ThreadEvent::TurnCompleted { thread_id, .. } => self.finish_turn(&thread_id).await,
            ThreadEvent::TurnFailed { thread_id, error } => self.fail_thread_turn(&thread_id, &error),
            ThreadEvent::StateChanged { thread_id, state } => match state {
                ThreadState::Idle => self.finish_turn(&thread_id).await,
                ThreadState::Running | ThreadState::AwaitingConfirmation => self.mark_thread_busy(&thread_id),
                ThreadState::Failed => self.fail_thread_turn(&thread_id, "thread failed"),
                ThreadState::Closed => self.close_thread(&thread_id),
            },
            ThreadEvent::ThreadClosed { thread_id } => self.close_thread(&thread_id),
        }
    }

    async fn finish_turn(&self, thread_id: &str) -> Result<(), BrokerError> {
        let Some(agent) = self.store.find_agent_by_thread(thread_id)? else {
            return Ok(());
        };
        {
            let _guard = self.dispatch.lock().await;
            let runtime = self.runtime_of(&agent);
            let mut completed = false;
            let mut next = runtime.clone();
            match runtime {
                AgentRuntime::Busy {
                    batch_id: Some(batch_id),
                    ..
                }
                | AgentRuntime::Dispatching { batch_id } => {
                    self.store.complete_batch(batch_id, &now())?;
                    next = AgentRuntime::Idle;
                    completed = true;
                }
                AgentRuntime::Busy { batch_id: None, .. } => {
                    next = AgentRuntime::Idle;
                    completed = true;
                }
                AgentRuntime::Idle => {}
                AgentRuntime::Stopped | AgentRuntime::Unbound | AgentRuntime::Starting | AgentRuntime::Error { .. } => {}
            }
            if completed {
                self.lock_runtime().insert(agent.id.clone(), next);
                self.emit();
            }
        }
        let _ = self.dispatch_agent(&agent.id).await;
        Ok(())
    }

    fn mark_thread_busy(&self, thread_id: &str) -> Result<(), BrokerError> {
        let Some(agent) = self.store.find_agent_by_thread(thread_id)? else {
            return Ok(());
        };
        let mut runtime = self.lock_runtime();
        let current = runtime.get(&agent.id).cloned().unwrap_or(AgentRuntime::Idle);
        match current {
            AgentRuntime::Idle | AgentRuntime::Unbound => {
                runtime.insert(
                    agent.id,
                    AgentRuntime::Busy {
                        batch_id: None,
                        turn_id: None,
                    },
                );
                drop(runtime);
                self.emit();
            }
            _ => {}
        }
        Ok(())
    }

    fn fail_thread_turn(&self, thread_id: &str, error: &str) -> Result<(), BrokerError> {
        let Some(agent) = self.store.find_agent_by_thread(thread_id)? else {
            return Ok(());
        };
        let runtime = self.runtime_of(&agent);
        if let Some(batch_id) = match runtime {
            AgentRuntime::Busy { batch_id, .. } => batch_id,
            AgentRuntime::Dispatching { batch_id } => Some(batch_id),
            _ => None,
        } {
            self.store.fail_batch(batch_id, error, &now())?;
        }
        self.lock_runtime().insert(
            agent.id.clone(),
            AgentRuntime::Error {
                message: error.to_owned(),
            },
        );
        self.emit();
        Ok(())
    }

    fn close_thread(&self, thread_id: &str) -> Result<(), BrokerError> {
        let Some(agent) = self.store.find_agent_by_thread(thread_id)? else {
            return Ok(());
        };
        let runtime = self.runtime_of(&agent);
        if let Some(batch_id) = match runtime {
            AgentRuntime::Busy { batch_id, .. } => batch_id,
            AgentRuntime::Dispatching { batch_id } => Some(batch_id),
            _ => None,
        } {
            self.store.fail_batch(batch_id, "thread closed", &now())?;
        }
        self.store.set_agent_thread(&agent.id, None, &now())?;
        self.lock_runtime().insert(agent.id.clone(), AgentRuntime::Unbound);
        self.emit();
        Ok(())
    }

    pub fn has_agent(&self, id: &str) -> Result<bool, BrokerError> { Ok(self.store.find_agent(id)?.is_some()) }

    pub fn resolve_actor(&self, thread_id: &str) -> Result<Option<ActorIdentity>, BrokerError> {
        let agent = self.store.find_agent_by_thread(thread_id)?;
        Ok(agent.map(|agent| ActorIdentity {
            agent_id: agent.id,
            role: agent.role,
        }))
    }

    pub fn notifications(&self, agent_id: &str, limit: u32) -> Result<Vec<Notification>, BrokerError> {
        Ok(self.store.notifications_for_agent(agent_id, limit.clamp(1, MAX_READ_LIMIT))?)
    }

    pub fn batches(&self, agent_id: &str, limit: u32) -> Result<Vec<DeliveryBatch>, BrokerError> {
        Ok(self.store.list_batches(agent_id, limit.clamp(1, MAX_READ_LIMIT))?)
    }

    fn agent_instructions(&self, agent: &Agent) -> String {
        if let Some(instructions) = agent.instructions.as_deref()
            && !instructions.trim().is_empty()
        {
            return instructions.to_owned();
        }
        if let Some(role) = agent.role.as_deref() {
            let path = self.roles_dir.join(format!("{role}.md"));
            if let Ok(charter) = std::fs::read_to_string(path)
                && !charter.trim().is_empty()
            {
                return charter;
            }
        }
        default_agent_charter(&agent.id)
    }
}

fn validate_agent_notification(notification: &NewNotification, agent: &Agent) -> Result<(), BrokerError> {
    if notification.agent_id != agent.id {
        return Err(BrokerError::UnknownAgent(notification.agent_id.clone()));
    }
    validate_non_empty("source", &notification.source, MAX_SOURCE_BYTES)?;
    validate_non_empty("kind", &notification.kind, MAX_KIND_BYTES)?;
    validate_len("title", &notification.title, MAX_NOTIFICATION_TITLE_BYTES)?;
    validate_non_empty("body", &notification.body, MAX_NOTIFICATION_BODY_BYTES)?;
    validate_optional("coalesce_key", notification.coalesce_key.as_deref(), MAX_COALESCE_KEY_BYTES)?;
    validate_optional("dedupe_key", notification.dedupe_key.as_deref(), MAX_DEDUPE_KEY_BYTES)?;
    let payload_bytes = notification.payload.to_string().len();
    if payload_bytes > MAX_NOTIFICATION_PAYLOAD_BYTES {
        return Err(CoreError::FieldTooLong {
            field: "payload",
            bytes: payload_bytes,
            max: MAX_NOTIFICATION_PAYLOAD_BYTES,
        }
        .into());
    }
    Ok(())
}
