use std::{path::PathBuf, time::Duration};

use roost_broker::prelude::*;
use roost_core::prelude::*;
use roost_store::SqliteStore;

fn test_broker() -> RoostBroker {
    RoostBroker::new(
        SqliteStore::open_in_memory().unwrap(),
        RoostConfig {
            roles_dir: PathBuf::from("/nonexistent"),
            max_hops: DEFAULT_MAX_HOPS,
        },
    )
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
    tokio::time::sleep(Duration::from_millis(25)).await;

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
    tokio::time::sleep(Duration::from_millis(25)).await;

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
    match broker.wait_for_messages(&new.token, Some(500)).await.unwrap() {
        WaitOutcome::Messages(messages) => assert_eq!(messages[0].id, sent.id),
        other => panic!("expected requeued message, got {other:?}"),
    }

    match broker.send_message(&old.token, "designer", "re", "still here?", None) {
        Err(BrokerError::TokenRevoked(role)) => assert_eq!(role, "dev-agent"),
        other => panic!("expected token revoked, got {other:?}"),
    }
}

#[test]
fn message_limits_are_enforced() {
    let broker = test_broker();
    let alice = broker.assume_role("alice").unwrap();
    let _bob = broker.assume_role("bob").unwrap();

    match broker.send_message(&alice.token, "bob", "   ", "hi", None) {
        Err(BrokerError::EmptySubject) => {}
        other => panic!("expected empty subject error, got {other:?}"),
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
}

#[tokio::test]
async fn hop_limit_holds_mail_for_a_human_without_waking() {
    let broker = RoostBroker::new(
        SqliteStore::open_in_memory().unwrap(),
        RoostConfig {
            roles_dir: PathBuf::from("/nonexistent"),
            max_hops: 0,
        },
    );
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

    let agents = broker.list_agents().unwrap();
    let alice_status = agents.iter().find(|agent| agent.role == "alice").unwrap();
    assert_eq!(alice_status.unread, 0);
    assert_eq!(alice_status.needs_human, 1);
}
