use std::{path::PathBuf, sync::Arc, time::Duration};

use roost_broker::prelude::*;
use roost_core::prelude::*;
use roost_store::SqliteStore;
use serde_json::json;

fn test_orchestrator() -> (AgentOrchestrator, Arc<FakeThreadHost>) {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let host = Arc::new(FakeThreadHost::new());
    let orchestrator = AgentOrchestrator::new(store, PathBuf::from("/nonexistent"), host.clone());
    (orchestrator, host)
}

fn create_agent(id: &str, autostart: bool) -> CreateAgent {
    CreateAgent {
        id: id.to_owned(),
        display_name: None,
        role: None,
        instructions: None,
        workspace: Some(".".to_owned()),
        profile: None,
        model: None,
        autostart,
    }
}

fn notification(agent: &str, title: &str, body: &str) -> NewNotification {
    NewNotification {
        agent_id: agent.to_owned(),
        source: "file-watcher".to_owned(),
        kind: "files_changed".to_owned(),
        title: title.to_owned(),
        body: body.to_owned(),
        payload: json!({}),
        coalesce_key: None,
        dedupe_key: None,
    }
}

async fn complete_turn(orchestrator: &AgentOrchestrator, host: &FakeThreadHost, thread_id: &str) {
    let event = host.complete_turn(thread_id).expect("thread exists");
    orchestrator.handle_thread_event(event).await.unwrap();
}

#[tokio::test]
async fn autostart_creates_thread_and_returns_to_idle() {
    let (orchestrator, host) = test_orchestrator();
    let status = orchestrator.create_agent(create_agent("kiwi", true)).await.unwrap();
    let thread_id = status.thread_id.clone().expect("thread bound");
    assert_eq!(
        status.runtime,
        AgentRuntime::Busy {
            batch_id: None,
            turn_id: None
        }
    );
    assert_eq!(host.prompts(&thread_id).len(), 1);
    assert!(host.instructions(&thread_id).unwrap().contains("kiwi"));

    complete_turn(&orchestrator, &host, &thread_id).await;
    assert_eq!(orchestrator.status("kiwi").unwrap().runtime, AgentRuntime::Idle);
}

#[tokio::test]
async fn notification_lazily_creates_thread_with_context() {
    let (orchestrator, host) = test_orchestrator();
    let status = orchestrator.create_agent(create_agent("kiwi", false)).await.unwrap();
    assert_eq!(status.runtime, AgentRuntime::Unbound);
    assert!(status.thread_id.is_none());

    let result = orchestrator
        .notify(notification("kiwi", "2 files changed", "src/foo.rs\nsrc/bar.rs"))
        .await
        .unwrap();
    assert!(result.accepted);
    assert!(!result.duplicate);

    let status = orchestrator.status("kiwi").unwrap();
    let thread_id = status.thread_id.clone().expect("thread created on demand");
    assert_eq!(
        status.runtime,
        AgentRuntime::Busy {
            batch_id: Some(1),
            turn_id: None
        }
    );
    assert_eq!(status.queue_depth, 0);
    let prompts = host.prompts(&thread_id);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].text.contains("2 files changed"));
    assert!(prompts[0].text.contains("src/foo.rs"));
}

#[tokio::test]
async fn busy_agent_queues_and_coalesces_into_one_follow_up() {
    let (orchestrator, host) = test_orchestrator();
    let status = orchestrator.create_agent(create_agent("kiwi", true)).await.unwrap();
    let thread_id = status.thread_id.clone().unwrap();
    complete_turn(&orchestrator, &host, &thread_id).await;

    orchestrator.notify(notification("kiwi", "first", "src/a.rs")).await.unwrap();
    assert_eq!(host.prompts(&thread_id).len(), 2);
    assert!(matches!(
        orchestrator.status("kiwi").unwrap().runtime,
        AgentRuntime::Busy { .. }
    ));

    let mut older = notification("kiwi", "watch batch 1", "src/b.rs");
    older.coalesce_key = Some("watch:7".to_owned());
    let mut newer = notification("kiwi", "watch batch 2", "src/c.rs");
    newer.coalesce_key = Some("watch:7".to_owned());
    orchestrator.notify(older).await.unwrap();
    orchestrator.notify(newer).await.unwrap();
    assert_eq!(host.prompts(&thread_id).len(), 2, "no concurrent prompt while busy");
    assert_eq!(orchestrator.status("kiwi").unwrap().queue_depth, 2);

    complete_turn(&orchestrator, &host, &thread_id).await;
    let prompts = host.prompts(&thread_id);
    assert_eq!(prompts.len(), 3, "one coalesced follow-up");
    assert!(prompts[2].text.contains("watch batch 2"));
    assert!(!prompts[2].text.contains("watch batch 1"));
    assert_eq!(orchestrator.status("kiwi").unwrap().queue_depth, 0);

    complete_turn(&orchestrator, &host, &thread_id).await;
    assert_eq!(orchestrator.status("kiwi").unwrap().runtime, AgentRuntime::Idle);
}

#[tokio::test]
async fn duplicate_notification_is_idempotent() {
    let (orchestrator, host) = test_orchestrator();
    let status = orchestrator.create_agent(create_agent("kiwi", true)).await.unwrap();
    let thread_id = status.thread_id.clone().unwrap();
    complete_turn(&orchestrator, &host, &thread_id).await;

    let mut first = notification("kiwi", "files changed", "src/a.rs");
    first.dedupe_key = Some("watch:7:batch-1".to_owned());
    let mut second = first.clone();
    second.title = "duplicate title".to_owned();
    let first_result = orchestrator.notify(first).await.unwrap();
    let second_result = orchestrator.notify(second).await.unwrap();
    assert!(!first_result.duplicate);
    assert!(second_result.duplicate);
    assert_eq!(first_result.notification_id, second_result.notification_id);
    assert_eq!(host.prompts(&thread_id).len(), 2, "only one delivery");
}

#[tokio::test]
async fn failed_turn_requeues_batch_for_a_later_retry() {
    let (orchestrator, host) = test_orchestrator();
    let status = orchestrator.create_agent(create_agent("kiwi", true)).await.unwrap();
    let thread_id = status.thread_id.clone().unwrap();
    complete_turn(&orchestrator, &host, &thread_id).await;

    orchestrator
        .notify(notification("kiwi", "files changed", "src/a.rs"))
        .await
        .unwrap();
    assert_eq!(host.prompts(&thread_id).len(), 2);

    let event = host.fail_turn(&thread_id, "model error").unwrap();
    orchestrator.handle_thread_event(event).await.unwrap();
    let status = orchestrator.status("kiwi").unwrap();
    assert_eq!(
        status.runtime,
        AgentRuntime::Error {
            message: "model error".to_owned()
        }
    );
    assert_eq!(status.queue_depth, 1);

    host.set_state(&thread_id, ThreadState::Idle);
    orchestrator.dispatch_agent("kiwi").await.unwrap();
    let prompts = host.prompts(&thread_id);
    assert_eq!(prompts.len(), 3);
    assert!(prompts[2].text.contains("files changed"));
}

#[tokio::test]
async fn stopped_agent_queues_without_prompting() {
    let (orchestrator, host) = test_orchestrator();
    let status = orchestrator.create_agent(create_agent("kiwi", true)).await.unwrap();
    let thread_id = status.thread_id.clone().unwrap();
    complete_turn(&orchestrator, &host, &thread_id).await;
    orchestrator.stop_agent("kiwi").unwrap();

    orchestrator
        .notify(notification("kiwi", "files changed", "src/a.rs"))
        .await
        .unwrap();
    assert_eq!(host.prompts(&thread_id).len(), 1);
    assert_eq!(orchestrator.status("kiwi").unwrap().queue_depth, 1);
}

#[tokio::test]
async fn thread_close_unbinds_and_requeues_active_batch() {
    let (orchestrator, host) = test_orchestrator();
    let status = orchestrator.create_agent(create_agent("kiwi", true)).await.unwrap();
    let thread_id = status.thread_id.clone().unwrap();
    complete_turn(&orchestrator, &host, &thread_id).await;

    orchestrator
        .notify(notification("kiwi", "files changed", "src/a.rs"))
        .await
        .unwrap();
    orchestrator
        .handle_thread_event(ThreadEvent::ThreadClosed {
            thread_id: thread_id.clone(),
        })
        .await
        .unwrap();
    let status = orchestrator.status("kiwi").unwrap();
    assert_eq!(status.runtime, AgentRuntime::Unbound);
    assert!(status.thread_id.is_none());
    assert_eq!(status.queue_depth, 1);
}

#[tokio::test]
async fn resolve_actor_maps_thread_to_agent() {
    let (orchestrator, _host) = test_orchestrator();
    let status = orchestrator.create_agent(create_agent("kiwi", true)).await.unwrap();
    let actor = orchestrator
        .resolve_actor(status.thread_id.as_deref().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(actor.agent_id, "kiwi");
    assert!(orchestrator.resolve_actor("missing").unwrap().is_none());
}

#[tokio::test]
async fn unknown_agent_notifications_are_rejected() {
    let (orchestrator, _host) = test_orchestrator();
    let error = orchestrator
        .notify(notification("nobody", "files changed", "src/a.rs"))
        .await
        .unwrap_err();
    assert!(matches!(error, BrokerError::UnknownAgent(_)));
}

#[tokio::test]
async fn notification_can_target_the_agents_role() {
    let (orchestrator, host) = test_orchestrator();
    let mut request = create_agent("kiwi", true);
    request.role = Some("qa".to_owned());
    let status = orchestrator.create_agent(request).await.unwrap();
    let thread_id = status.thread_id.clone().unwrap();
    complete_turn(&orchestrator, &host, &thread_id).await;

    let mut note = notification("qa", "role targeted", "src/a.rs");
    note.source = "message-board".to_owned();
    let result = orchestrator.notify(note).await.unwrap();
    assert!(result.accepted);
    assert_eq!(host.prompts(&thread_id).len(), 2);
    assert!(host.prompts(&thread_id)[1].text.contains("role targeted"));
}

#[tokio::test]
async fn roles_are_one_to_one_across_managed_agents() {
    let (orchestrator, _host) = test_orchestrator();
    let mut first = create_agent("kiwi", false);
    first.role = Some("qa".to_owned());
    orchestrator.create_agent(first).await.unwrap();

    let mut second = create_agent("other", false);
    second.role = Some("QA".to_owned());
    let error = orchestrator.create_agent(second).await.unwrap_err();
    match error {
        BrokerError::RoleInUse(_) => {}
        other => panic!("expected RoleInUse, got {other:?}"),
    }
}

#[tokio::test]
async fn reconcile_completes_in_flight_batch_when_thread_is_idle() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let host = Arc::new(FakeThreadHost::new());
    let orchestrator = AgentOrchestrator::new(store, PathBuf::from("/nonexistent"), host.clone());
    let status = orchestrator.create_agent(create_agent("kiwi", true)).await.unwrap();
    let thread_id = status.thread_id.clone().unwrap();
    complete_turn(&orchestrator, &host, &thread_id).await;

    orchestrator
        .notify(notification("kiwi", "files changed", "src/a.rs"))
        .await
        .unwrap();
    assert!(matches!(
        orchestrator.status("kiwi").unwrap().runtime,
        AgentRuntime::Busy { .. }
    ));

    // The turn finished in Zed while Roost was not listening for events.
    host.complete_turn(&thread_id).expect("thread exists");
    orchestrator.reconcile().await.unwrap();

    assert_eq!(orchestrator.status("kiwi").unwrap().runtime, AgentRuntime::Idle);
    let batches = orchestrator.batches("kiwi", 10).unwrap();
    assert_eq!(batches[0].status, BatchStatus::Completed);
}

#[tokio::test]
async fn reconcile_rebinds_missing_thread_when_autostart() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let host = Arc::new(FakeThreadHost::new());
    let orchestrator = AgentOrchestrator::new(store, PathBuf::from("/nonexistent"), host.clone());
    let status = orchestrator.create_agent(create_agent("kiwi", true)).await.unwrap();
    let old_thread_id = status.thread_id.clone().unwrap();
    complete_turn(&orchestrator, &host, &old_thread_id).await;

    host.forget_thread(&old_thread_id);
    orchestrator.reconcile().await.unwrap();

    let status = orchestrator.status("kiwi").unwrap();
    assert_ne!(status.thread_id.as_deref(), Some(old_thread_id.as_str()));
    assert!(status.thread_id.is_some());
    assert!(matches!(status.runtime, AgentRuntime::Busy { .. }));
}

#[tokio::test]
async fn driver_ignores_trailing_idle_after_turn_completed() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let host = Arc::new(FakeThreadHost::new());
    let orchestrator = Arc::new(AgentOrchestrator::new(store, PathBuf::from("/nonexistent"), host.clone()));
    let driver = tokio::spawn(orchestrator.clone().run_driver(Duration::from_millis(10)));

    let status = orchestrator.create_agent(create_agent("kiwi", true)).await.unwrap();
    let thread_id = status.thread_id.clone().unwrap();
    let event = host.complete_turn(&thread_id).expect("thread exists");
    orchestrator.handle_thread_event(event).await.unwrap();

    orchestrator
        .notify(notification("kiwi", "first", "src/a.rs"))
        .await
        .unwrap();
    orchestrator
        .notify(notification("kiwi", "second", "src/b.rs"))
        .await
        .unwrap();
    assert_eq!(host.prompts(&thread_id).len(), 2);

    // Zed emits turn.completed and then a trailing state_changed(idle) for the
    // same turn. The driver must dispatch the queued follow-up and not let the
    // trailing idle event complete that fresh batch.
    let completed = host.complete_turn(&thread_id).expect("thread exists");
    host.push_event(completed);
    host.push_event(ThreadEvent::StateChanged {
        thread_id: thread_id.clone(),
        state: ThreadState::Idle,
    });

    for _ in 0..100 {
        if host.prompts(&thread_id).len() == 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(host.prompts(&thread_id).len(), 3, "follow-up batch should dispatch");
    tokio::time::sleep(Duration::from_millis(50)).await;

    match orchestrator.status("kiwi").unwrap().runtime {
        AgentRuntime::Busy {
            batch_id: Some(2), ..
        } => {}
        other => panic!("expected Busy on batch 2, got {other:?}"),
    }
    let batches = orchestrator.batches("kiwi", 10).unwrap();
    assert_eq!(batches[0].id, 2);
    assert_eq!(batches[0].status, BatchStatus::Dispatched);

    driver.abort();
}

#[tokio::test]
async fn reconcile_restores_busy_state_for_running_thread() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let host = Arc::new(FakeThreadHost::new());
    let first = AgentOrchestrator::new(store.clone(), PathBuf::from("/nonexistent"), host.clone());
    first.create_agent(create_agent("kiwi", true)).await.unwrap();

    // A fresh orchestrator models a plugin restart: runtime starts optimistic
    // until reconcile asks the thread host what the thread is actually doing.
    let restarted = AgentOrchestrator::new(store, PathBuf::from("/nonexistent"), host);
    assert_eq!(restarted.status("kiwi").unwrap().runtime, AgentRuntime::Idle);
    restarted.reconcile().await.unwrap();

    match restarted.status("kiwi").unwrap().runtime {
        AgentRuntime::Busy { turn_id, .. } => assert!(turn_id.is_some()),
        other => panic!("expected Busy, got {other:?}"),
    }
}
