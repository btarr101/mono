use std::{path::PathBuf, sync::Arc};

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
