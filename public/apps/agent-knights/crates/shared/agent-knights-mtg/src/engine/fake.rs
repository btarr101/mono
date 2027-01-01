use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use agent_knights_core::{ActionRejection, GameActionPayload, PendingGameAction};
use tokio::sync::mpsc;

use super::{
    DecisionSubmission, DecisionVerdict, EngineDecisionRequest, EngineDecisionResponder, EngineDriver, EngineEvent,
    EngineOutcome, EngineSession, ReplayAction, recv_decision_submission, wait_for_commit_ack,
};
use crate::{
    deck::EngineSetup,
    error::{EngineError, MtgError, MtgResult, ReplayDivergenceReason},
    event::RawGameEvent,
    state::EngineSnapshot,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeEngineStep {
    Events {
        events: Vec<RawGameEvent>,
    },
    Decision {
        action: PendingGameAction,
        snapshot: Option<EngineSnapshot>,
    },
    DecisionRejectedOnce {
        action: PendingGameAction,
        snapshot: Option<EngineSnapshot>,
        rejection: ActionRejection,
    },
    TurnCompleted {
        turn: u32,
        events: Vec<RawGameEvent>,
    },
    Finish {
        outcome: EngineOutcome,
        snapshot: Option<EngineSnapshot>,
        events: Vec<RawGameEvent>,
    },
}

#[derive(Clone)]
pub struct FakeEngineDriver {
    steps: Arc<Vec<FakeEngineStep>>,
    replies: Arc<Mutex<Vec<GameActionPayload>>>,
}

impl FakeEngineDriver {
    pub fn new(steps: Vec<FakeEngineStep>) -> Self {
        Self {
            steps: Arc::new(steps),
            replies: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn replies(&self) -> Vec<GameActionPayload> { self.replies.lock().map(|replies| replies.clone()).unwrap_or_default() }
}

impl FakeEngineDriver {
    fn spawn_with_replay(&self, replay: Option<Vec<ReplayAction>>) -> MtgResult<EngineSession> {
        let (tx, rx) = mpsc::unbounded_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let steps = self.steps.clone();
        let replies = self.replies.clone();
        let stop_thread = stop.clone();
        let join = thread::Builder::new()
            .name("agent-knights-fake-engine".to_owned())
            .spawn(move || run_fake_engine(steps, replies, tx, stop_thread, replay))
            .map_err(|error| MtgError::Engine(EngineError::SpawnFakeThread(error)))?;
        Ok(EngineSession {
            events: rx,
            stop,
            join: Some(join),
        })
    }
}

impl EngineDriver for FakeEngineDriver {
    fn spawn(&self, _setup: EngineSetup) -> MtgResult<EngineSession> { self.spawn_with_replay(None) }

    fn spawn_replay(&self, _setup: EngineSetup, actions: Vec<ReplayAction>) -> MtgResult<EngineSession> {
        self.spawn_with_replay(Some(actions))
    }
}

fn run_fake_engine(
    steps: Arc<Vec<FakeEngineStep>>,
    replies: Arc<Mutex<Vec<GameActionPayload>>>,
    tx: mpsc::UnboundedSender<EngineEvent>,
    stop: Arc<AtomicBool>,
    replay: Option<Vec<ReplayAction>>,
) {
    // An empty replay log still means "rebuilding persisted state": suppress
    // events until the first live decision so history is not appended twice.
    let replay_total = replay.as_ref().map_or(0, Vec::len);
    let mut replaying = replay.is_some();
    let mut replay = std::collections::VecDeque::from(replay.unwrap_or_default());
    let mut consumed = 0usize;

    for step in steps.iter() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let mut reject_once = match step {
            FakeEngineStep::DecisionRejectedOnce { rejection, .. } => Some(rejection.clone()),
            _ => None,
        };
        match step.clone() {
            FakeEngineStep::Events { events } => {
                if !replaying && tx.send(EngineEvent::Events { events }).is_err() {
                    return;
                }
            }
            FakeEngineStep::Decision { action, snapshot } | FakeEngineStep::DecisionRejectedOnce { action, snapshot, .. } => {
                if replaying {
                    if let Some(recorded) = replay.pop_front() {
                        let index = consumed;
                        consumed += 1;
                        let _ = tx.send(EngineEvent::ReplaySnapshot {
                            index,
                            snapshot: snapshot.clone().unwrap_or_default(),
                        });
                        if recorded.seat != action.seat {
                            let _ = tx.send(EngineEvent::ReplayFailed {
                                error: MtgError::ReplayDivergence {
                                    index,
                                    reason: ReplayDivergenceReason::SeatMismatch {
                                        recorded: recorded.seat,
                                        expected: action.seat,
                                    },
                                },
                            });
                            return;
                        }
                        if let Err(error) = action.parse_submission(recorded.payload.clone()) {
                            let _ = tx.send(EngineEvent::ReplayFailed {
                                error: MtgError::ReplayDivergence {
                                    index,
                                    reason: ReplayDivergenceReason::InvalidSubmission(error),
                                },
                            });
                            return;
                        }
                        if let Ok(mut replies) = replies.lock() {
                            replies.push(recorded.payload);
                        }
                        let _ = tx.send(EngineEvent::ReplayProgress {
                            replayed: index + 1,
                            total: replay_total,
                        });
                        continue;
                    }
                    replaying = false;
                }

                let (submission_tx, submission_rx) = std::sync::mpsc::channel();
                let event = EngineEvent::Decision(EngineDecisionRequest {
                    action,
                    snapshot: snapshot.unwrap_or_default(),
                    responder: EngineDecisionResponder { sender: submission_tx },
                });
                if tx.send(event).is_err() {
                    return;
                }
                loop {
                    let Some(DecisionSubmission {
                        action: accepted,
                        verdict,
                        ready,
                    }) = recv_decision_submission(&submission_rx, stop.as_ref())
                    else {
                        return;
                    };
                    if let Some(rejection) = reject_once.take() {
                        let _ = verdict.send(DecisionVerdict::Rejected(rejection));
                        continue;
                    }
                    if let Ok(mut replies) = replies.lock() {
                        replies.push(accepted.into_payload());
                    }
                    let _ = verdict.send(DecisionVerdict::Accepted);
                    wait_for_commit_ack(&ready, stop.as_ref());
                    break;
                }
            }
            FakeEngineStep::TurnCompleted { turn, events } => {
                if !replaying && tx.send(EngineEvent::TurnCompleted { turn, events }).is_err() {
                    return;
                }
            }
            FakeEngineStep::Finish {
                outcome,
                snapshot,
                events,
            } => {
                if replaying && !replay.is_empty() {
                    let _ = tx.send(EngineEvent::ReplayFailed {
                        error: MtgError::ReplayUnusedActions { remaining: replay.len() },
                    });
                    return;
                }
                let _ = tx.send(EngineEvent::Finished {
                    outcome,
                    snapshot: snapshot.unwrap_or_default(),
                    events: if replaying { Vec::new() } else { events },
                });
                return;
            }
        }
    }
    if replaying && !replay.is_empty() {
        let _ = tx.send(EngineEvent::ReplayFailed {
            error: MtgError::ReplayUnusedActions { remaining: replay.len() },
        });
    }
}
