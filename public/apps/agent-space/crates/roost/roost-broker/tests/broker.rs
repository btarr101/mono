use std::{path::PathBuf, time::Duration};

use roost_broker::prelude::*;
use roost_core::prelude::*;
use roost_store::SqliteStore;

fn test_broker_with_max_hops(max_hops: u32) -> RoostBroker {
    RoostBroker::new(
        SqliteStore::open_in_memory().unwrap(),
        RoostConfig {
            roles_dir: PathBuf::from("/nonexistent"),
            max_hops,
        },
    )
}

fn test_broker() -> RoostBroker { test_broker_with_max_hops(DEFAULT_MAX_HOPS) }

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
