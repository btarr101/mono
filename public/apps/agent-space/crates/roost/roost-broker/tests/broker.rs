use std::{path::PathBuf, time::Duration};

use roost_broker::prelude::*;
use roost_core::prelude::*;
use roost_store::SqliteStore;

fn test_broker_with(max_hops: u32, token_idle_timeout_secs: u64) -> RoostBroker {
    RoostBroker::new(
        SqliteStore::open_in_memory().unwrap(),
        RoostConfig {
            roles_dir: PathBuf::from("/nonexistent"),
            max_hops,
            token_idle_timeout_secs,
        },
    )
}

fn test_broker_with_max_hops(max_hops: u32) -> RoostBroker {
    test_broker_with(max_hops, DEFAULT_TOKEN_IDLE_TIMEOUT_SECS)
}

fn test_broker() -> RoostBroker {
    test_broker_with_max_hops(DEFAULT_MAX_HOPS)
}

async fn wait_until_online(broker: &RoostBroker, role: &str) {
    for _ in 0..200 {
        if broker
            .list_agents()
            .unwrap()
            .iter()
            .any(|agent| agent.role == role && agent.online)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("role {role} never parked");
}

#[tokio::test]
async fn parked_role_wakes_on_mail_and_ack_moves_state() {
    let broker = test_broker();
    let dev = broker.assume_role("dev-agent").unwrap();
    let designer = broker.assume_role("designer").unwrap();

    let waiter = {
        let broker = broker.clone();
        let token = dev.token.clone();
        tokio::spawn(async move { broker.wait_for_messages(&token, Some(2_000)).await })
    };
    wait_until_online(&broker, "dev-agent").await;

    let sent = broker
        .send_message(&designer.token, "dev-agent", "sync", "build is green", None)
        .unwrap();
    assert!(!sent.needs_human);

    let outcome = waiter.await.unwrap().unwrap();
    let messages = match outcome {
        WaitOutcome::Messages(messages) => messages,
        other => panic!("expected messages, got {other:?}"),
    };
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].id, sent.id);
    assert_eq!(messages[0].from, "designer");
    assert_eq!(messages[0].body, "build is green");

    let read = broker.read_messages(&dev.token, None, None, None).unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].state, DeliveryState::Claimed);

    assert_eq!(broker.ack(&dev.token, &[sent.id]).unwrap(), 1);
    let read = broker.read_messages(&dev.token, None, None, None).unwrap();
    assert_eq!(read[0].state, DeliveryState::Acked);
}

#[tokio::test]
async fn takeover_revokes_parked_waiter() {
    let broker = test_broker();
    let old = broker.assume_role("dev-agent").unwrap();

    let old_waiter = {
        let broker = broker.clone();
        let token = old.token.clone();
        tokio::spawn(async move { broker.wait_for_messages(&token, Some(5_000)).await })
    };
    wait_until_online(&broker, "dev-agent").await;

    let _new = broker.assume_role("dev-agent").unwrap();
    let outcome = old_waiter.await.unwrap().unwrap();
    match outcome {
        WaitOutcome::Revoked => {}
        other => panic!("expected revoked, got {other:?}"),
    }
}

#[tokio::test]
async fn takeover_requeues_mail_claimed_by_the_old_host() {
    let broker = test_broker();
    let old = broker.assume_role("dev-agent").unwrap();
    let designer = broker.assume_role("designer").unwrap();

    let sent = broker
        .send_message(&designer.token, "dev-agent", "review", "take a look", None)
        .unwrap();

    let first = broker.wait_for_messages(&old.token, Some(500)).await.unwrap();
    match first {
        WaitOutcome::Messages(messages) => assert_eq!(messages[0].id, sent.id),
        other => panic!("expected messages, got {other:?}"),
    }

    let new = broker.assume_role("dev-agent").unwrap();
    // The revoked host must not be able to claim the requeued mail even though
    // it is sitting unread for the role.
    match broker.wait_for_messages(&old.token, Some(50)).await.unwrap() {
        WaitOutcome::Revoked => {}
        other => panic!("revoked token should not claim mail, got {other:?}"),
    }
    match broker.wait_for_messages(&new.token, Some(500)).await.unwrap() {
        WaitOutcome::Messages(messages) => assert_eq!(messages[0].id, sent.id),
        other => panic!("expected requeued message, got {other:?}"),
    }

    match broker.send_message(&old.token, "designer", "re", "still here?", None) {
        Err(BrokerError::TokenRevoked(role)) => assert_eq!(role, "dev-agent"),
        other => panic!("expected token revoked, got {other:?}"),
    }
}

#[tokio::test]
async fn release_role_revokes_and_requeues_mail() {
    let broker = test_broker();
    let dev = broker.assume_role("dev-agent").unwrap();
    let designer = broker.assume_role("designer").unwrap();

    let sent = broker
        .send_message(&designer.token, "dev-agent", "review", "take a look", None)
        .unwrap();
    match broker.wait_for_messages(&dev.token, Some(500)).await.unwrap() {
        WaitOutcome::Messages(messages) => assert_eq!(messages[0].id, sent.id),
        other => panic!("expected messages, got {other:?}"),
    }

    broker.release_role(&dev.token).unwrap();
    match broker.wait_for_messages(&dev.token, Some(50)).await.unwrap() {
        WaitOutcome::Revoked => {}
        other => panic!("released token should be revoked, got {other:?}"),
    }

    let next = broker.assume_role("dev-agent").unwrap();
    match broker.wait_for_messages(&next.token, Some(500)).await.unwrap() {
        WaitOutcome::Messages(messages) => assert_eq!(messages[0].id, sent.id),
        other => panic!("expected requeued message, got {other:?}"),
    }
}

#[tokio::test]
async fn role_already_parked_is_rejected() {
    let broker = test_broker();
    let dev = broker.assume_role("dev-agent").unwrap();
    let designer = broker.assume_role("designer").unwrap();

    let waiter = {
        let broker = broker.clone();
        let token = dev.token.clone();
        tokio::spawn(async move { broker.wait_for_messages(&token, Some(2_000)).await })
    };
    wait_until_online(&broker, "dev-agent").await;

    match broker.wait_for_messages(&dev.token, Some(50)).await {
        Err(BrokerError::RoleAlreadyParked(role)) => assert_eq!(role, "dev-agent"),
        other => panic!("expected role already parked, got {other:?}"),
    }

    broker
        .send_message(&designer.token, "dev-agent", "sync", "wake up", None)
        .unwrap();
    match waiter.await.unwrap().unwrap() {
        WaitOutcome::Messages(messages) => assert_eq!(messages[0].subject, "sync"),
        other => panic!("expected messages, got {other:?}"),
    }
}

#[tokio::test]
async fn hop_limit_holds_mail_for_a_human_without_waking() {
    let broker = test_broker_with_max_hops(0);
    let alice = broker.assume_role("alice").unwrap();
    let bob = broker.assume_role("bob").unwrap();

    let first = broker.send_message(&alice.token, "bob", "ping", "hello", None).unwrap();
    let reply = broker
        .send_message(&bob.token, "alice", "re: ping", "hi", Some(first.id))
        .unwrap();
    assert_eq!(reply.hop, 1);
    assert!(reply.needs_human);

    match broker.wait_for_messages(&alice.token, Some(40)).await.unwrap() {
        WaitOutcome::Timeout => {}
        other => panic!("held mail should not wake, got {other:?}"),
    }

    let read = broker.read_messages(&alice.token, None, None, None).unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].state, DeliveryState::NeedsHuman);

    let agents = broker.list_agents().unwrap();
    let alice_status = agents.iter().find(|agent| agent.role == "alice").unwrap();
    assert_eq!(alice_status.unread, 0);
    assert_eq!(alice_status.needs_human, 1);
}

#[tokio::test]
async fn requeue_held_wakes_parked_role() {
    let broker = test_broker_with_max_hops(0);
    let alice = broker.assume_role("alice").unwrap();
    let bob = broker.assume_role("bob").unwrap();

    let first = broker.send_message(&alice.token, "bob", "ping", "hello", None).unwrap();
    let reply = broker
        .send_message(&bob.token, "alice", "re: ping", "hi", Some(first.id))
        .unwrap();
    assert!(reply.needs_human);

    let waiter = {
        let broker = broker.clone();
        let token = alice.token.clone();
        tokio::spawn(async move { broker.wait_for_messages(&token, Some(2_000)).await })
    };
    wait_until_online(&broker, "alice").await;

    assert_eq!(broker.requeue_held("alice").unwrap(), 1);
    let messages = match waiter.await.unwrap().unwrap() {
        WaitOutcome::Messages(messages) => messages,
        other => panic!("expected requeued mail, got {other:?}"),
    };
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].id, reply.id);
}

#[tokio::test]
async fn broadcast_excludes_sender() {
    let broker = test_broker();
    let alice = broker.assume_role("alice").unwrap();
    let bob = broker.assume_role("bob").unwrap();
    let carol = broker.assume_role("carol").unwrap();

    broker
        .send_message(&alice.token, "*", "announcement", "all hands", None)
        .unwrap();

    let agents = broker.list_agents().unwrap();
    let unread_for = |role: &str| {
        agents
            .iter()
            .find(|agent| agent.role == role)
            .map(|agent| agent.unread)
            .unwrap_or(0)
    };
    assert_eq!(unread_for("alice"), 0);
    assert_eq!(unread_for("bob"), 1);
    assert_eq!(unread_for("carol"), 1);

    let _ = (bob, carol);
}

#[tokio::test]
async fn system_sender_wakes_parked_role_and_rejects_role_labels() {
    let broker = test_broker();
    let dev = broker.assume_role("dev-agent").unwrap();
    let mut events = broker.subscribe();

    let waiter = {
        let broker = broker.clone();
        let token = dev.token.clone();
        tokio::spawn(async move { broker.wait_for_messages(&token, Some(2_000)).await })
    };
    wait_until_online(&broker, "dev-agent").await;

    let sent = broker
        .send_from_system("human", "dev-agent", "heads up", "ship it", None)
        .unwrap();
    assert!(!sent.needs_human);

    match waiter.await.unwrap().unwrap() {
        WaitOutcome::Messages(messages) => {
            assert_eq!(messages[0].id, sent.id);
            assert_eq!(messages[0].from, "human");
        }
        other => panic!("expected messages, got {other:?}"),
    }
    events.recv().await.unwrap();

    match broker.send_from_system("dev-agent", "dev-agent", "spoof", "x", None) {
        Err(BrokerError::InvalidSender(label)) => assert_eq!(label, "dev-agent"),
        other => panic!("expected invalid sender, got {other:?}"),
    }
    match broker.send_from_system("bad sender", "dev-agent", "spoof", "x", None) {
        Err(BrokerError::InvalidSender(_)) => {}
        other => panic!("expected invalid sender label, got {other:?}"),
    }
    match broker.send_from_system("bad/sender", "dev-agent", "spoof", "x", None) {
        Err(BrokerError::InvalidSender(_)) => {}
        other => panic!("expected invalid sender label, got {other:?}"),
    }
    broker
        .send_from_system("prod:watcher", "dev-agent", "tick", "ok", None)
        .unwrap();

    let recent = broker.recent_entries(Some(10)).unwrap();
    assert!(recent.iter().any(|entry| entry.message.id == sent.id));
}

#[test]
fn limits_redaction_and_reply_validation() {
    let broker = test_broker();
    let alice = broker.assume_role("alice").unwrap();
    let bob = broker.assume_role("bob").unwrap();
    let carol = broker.assume_role("carol").unwrap();

    match broker.assume_role("bad/role") {
        Err(BrokerError::Core(CoreError::InvalidRoleName(_))) => {}
        other => panic!("expected invalid role name, got {other:?}"),
    }

    for subject in ["", "   "] {
        let no_subject = broker.send_message(&alice.token, "bob", subject, "hi", None).unwrap();
        let mail = broker.read_messages(&bob.token, None, None, None).unwrap();
        assert!(
            mail.iter()
                .any(|entry| entry.message.id == no_subject.id && entry.message.subject.is_empty())
        );
    }
    let long_subject = "x".repeat(MAX_SUBJECT_BYTES + 1);
    match broker.send_message(&alice.token, "bob", &long_subject, "hi", None) {
        Err(BrokerError::MessageTooLong { field: "subject", .. }) => {}
        other => panic!("expected subject length error, got {other:?}"),
    }
    let long_body = "y".repeat(MAX_BODY_BYTES + 1);
    match broker.send_message(&alice.token, "bob", "subject", &long_body, None) {
        Err(BrokerError::MessageTooLong { field: "body", .. }) => {}
        other => panic!("expected body length error, got {other:?}"),
    }

    let secret = "rk1.abcdefgh12345678";
    match broker.send_message(&alice.token, "bob", secret, "hi", None) {
        Err(BrokerError::TokenLeak) => {}
        other => panic!("expected token leak (subject), got {other:?}"),
    }
    match broker.send_message(&alice.token, "bob", "subject", secret, None) {
        Err(BrokerError::TokenLeak) => {}
        other => panic!("expected token leak (body), got {other:?}"),
    }

    let first = broker.send_message(&alice.token, "bob", "ping", "hello", None).unwrap();
    match broker.send_message(&carol.token, "alice", "sneaky", "reply", Some(first.id)) {
        Err(BrokerError::ReplyTargetNotFound(id)) => assert_eq!(id, first.id),
        other => panic!("third party should not reply to someone else's mail, got {other:?}"),
    }
    let reply = broker
        .send_message(&bob.token, "alice", "re: ping", "hi", Some(first.id))
        .unwrap();
    assert_eq!(reply.hop, 1);
}

#[test]
fn list_roles_includes_charter_files_and_known_roles() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let roles_dir = std::env::temp_dir().join(format!("roost-broker-roles-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&roles_dir).unwrap();
    std::fs::write(roles_dir.join("designer.md"), "# designer\n").unwrap();
    std::fs::write(roles_dir.join("bad name.md"), "# ignored\n").unwrap();
    let broker = RoostBroker::new(
        SqliteStore::open_in_memory().unwrap(),
        RoostConfig {
            roles_dir: roles_dir.clone(),
            max_hops: DEFAULT_MAX_HOPS,
            token_idle_timeout_secs: DEFAULT_TOKEN_IDLE_TIMEOUT_SECS,
        },
    );
    let _dev = broker.assume_role("dev-agent").unwrap();

    let roles: Vec<_> = broker
        .list_roles()
        .unwrap()
        .into_iter()
        .map(|info| (info.role, info.has_charter, info.online, info.unread))
        .collect();
    assert_eq!(
        roles,
        vec![
            ("designer".to_owned(), true, false, 0),
            ("dev-agent".to_owned(), false, false, 0)
        ]
    );

    std::fs::remove_dir_all(&roles_dir).unwrap();
}

#[tokio::test]
async fn idle_token_expires_and_requeues_claimed_mail() {
    let broker = test_broker_with(DEFAULT_MAX_HOPS, 1);
    let alice = broker.assume_role("alice").unwrap();
    let bob = broker.assume_role("bob").unwrap();
    let sent = broker.send_message(&bob.token, "alice", "ping", "hello", None).unwrap();

    match broker.wait_for_messages(&alice.token, Some(1_000)).await.unwrap() {
        WaitOutcome::Messages(messages) => assert_eq!(messages[0].id, sent.id),
        other => panic!("expected messages, got {other:?}"),
    }
    // Alice is unparked with claimed mail; let her idle timeout pass.
    tokio::time::sleep(Duration::from_millis(1_200)).await;

    let agents = broker.list_agents().unwrap();
    let alice_status = agents.iter().find(|agent| agent.role == "alice").unwrap();
    assert_eq!(alice_status.unread, 1);
    assert_eq!(alice_status.in_flight, 0);
    match broker.ack(&alice.token, &[sent.id]) {
        Err(BrokerError::TokenRevoked(_)) => {}
        other => panic!("expected revoked token, got {other:?}"),
    }
}

#[tokio::test]
async fn parked_wait_heartbeat_keeps_token_alive() {
    let broker = test_broker_with(DEFAULT_MAX_HOPS, 2);
    let alice = broker.assume_role("alice").unwrap();

    // Parked longer than the idle timeout; the heartbeat must keep the token active.
    match broker.wait_for_messages(&alice.token, Some(2_500)).await.unwrap() {
        WaitOutcome::Timeout => {}
        other => panic!("expected timeout, got {other:?}"),
    }
    match broker.wait_for_messages(&alice.token, Some(50)).await.unwrap() {
        WaitOutcome::Timeout => {}
        other => panic!("token should still be valid, got {other:?}"),
    }
}

#[tokio::test]
async fn read_limit_clamps_and_large_timeout_does_not_panic() {
    let broker = test_broker();
    let alice = broker.assume_role("alice").unwrap();
    let bob = broker.assume_role("bob").unwrap();

    for index in 0..3 {
        broker
            .send_message(&bob.token, "alice", "msg", &format!("body {index}"), None)
            .unwrap();
    }

    let outcome = broker.wait_for_messages(&alice.token, Some(u64::MAX)).await.unwrap();
    match outcome {
        WaitOutcome::Messages(messages) => assert_eq!(messages.len(), 3),
        other => panic!("expected messages, got {other:?}"),
    }

    let one = broker.read_messages(&alice.token, None, Some(0), None).unwrap();
    assert_eq!(one.len(), 1);
    let all = broker.read_messages(&alice.token, None, Some(999), None).unwrap();
    assert_eq!(all.len(), 3);
    let queried = broker.read_messages(&alice.token, None, None, Some("body 1")).unwrap();
    assert_eq!(queried.len(), 1);
    assert_eq!(queried[0].message.body, "body 1");
}

#[tokio::test]
async fn offline_role_reports_gone_for_seconds() {
    let broker = test_broker();
    let alice = broker.assume_role("alice").unwrap();

    let status = broker
        .list_agents()
        .unwrap()
        .into_iter()
        .find(|agent| agent.role == "alice")
        .unwrap();
    assert!(!status.online);
    assert!(status.gone_for_seconds.is_some());

    let waiter = {
        let broker = broker.clone();
        let token = alice.token.clone();
        tokio::spawn(async move { broker.wait_for_messages(&token, Some(5_000)).await })
    };
    wait_until_online(&broker, "alice").await;

    let status = broker
        .list_agents()
        .unwrap()
        .into_iter()
        .find(|agent| agent.role == "alice")
        .unwrap();
    assert!(status.online);
    assert_eq!(status.gone_for_seconds, None);

    broker.release_role(&alice.token).unwrap();
    match waiter.await.unwrap().unwrap() {
        WaitOutcome::Revoked => {}
        WaitOutcome::Messages(_) | WaitOutcome::Timeout => panic!("expected revoked waiter"),
    }

    let first = broker
        .list_agents()
        .unwrap()
        .into_iter()
        .find(|agent| agent.role == "alice")
        .unwrap()
        .gone_for_seconds
        .unwrap();
    tokio::time::sleep(Duration::from_millis(1_100)).await;
    let later = broker
        .list_agents()
        .unwrap()
        .into_iter()
        .find(|agent| agent.role == "alice")
        .unwrap()
        .gone_for_seconds
        .unwrap();
    assert!(later > first, "expected gone_for_seconds to grow: {first} -> {later}");
}
