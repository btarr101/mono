use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use roost_core::prelude::*;
use roost_store::prelude::*;

fn hash(tag: &str) -> [u8; 32] {
    token_hash(&format!("rk1.{tag}"))
}

fn temp_db_path(tag: &str) -> PathBuf {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("roost-store-{tag}-{}-{nonce}.sqlite3", std::process::id()))
}

fn remove_db(path: &PathBuf) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(format!("{}.lock", path.display()));
    let _ = std::fs::remove_file(format!("{}-wal", path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", path.display()));
}

fn message<'a>(from: &'a str, to: &'a str, subject: &'a str, body: &'a str) -> NewMessage<'a> {
    NewMessage {
        token_hash: None,
        from_role: from,
        to_role: to,
        subject,
        body,
        reply_to: None,
        hop: 0,
        mode: DeliveryMode::Waking,
    }
}

#[test]
fn temp_file_store_reopens_and_keeps_data() {
    let path = temp_db_path("reopen");
    let token = hash("reopen");

    {
        let store = SqliteStore::open(&path).unwrap();
        store.assume_role("dev-agent", &token, "t0").unwrap();
        store
            .insert_message(message("human", "dev-agent", "hi", "there"), "t1")
            .unwrap();
    }

    let reopened = SqliteStore::open(&path).unwrap();
    assert_eq!(reopened.roles().unwrap(), vec!["dev-agent"]);
    let status = reopened.token_status(&token).unwrap().unwrap();
    assert_eq!(status.role, "dev-agent");
    assert!(!status.revoked);
    let entries = reopened.read_messages("dev-agent", None, 50, None).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].message.subject, "hi");

    drop(reopened);
    remove_db(&path);
}

#[test]
fn assume_role_revokes_previous_token_and_requeues_claims() {
    let store = SqliteStore::open_in_memory().unwrap();
    let first = hash("first");
    let second = hash("second");

    store.assume_role("dev-agent", &first, "t0").unwrap();
    store
        .insert_message(message("designer", "dev-agent", "review", "take a look"), "t1")
        .unwrap();

    match store.claim_unread("dev-agent", &first, "t2").unwrap() {
        ClaimOutcome::Messages(messages) => assert_eq!(messages.len(), 1),
        other => panic!("expected claimed messages, got {other:?}"),
    }
    assert_eq!(store.delivery_counts("dev-agent").unwrap().claimed, 1);

    store.assume_role("dev-agent", &second, "t3").unwrap();
    assert!(store.token_status(&first).unwrap().unwrap().revoked);
    assert!(!store.token_status(&second).unwrap().unwrap().revoked);

    // The revoked waiter cannot claim the requeued mail.
    match store.claim_unread("dev-agent", &first, "t4").unwrap() {
        ClaimOutcome::Revoked => {}
        other => panic!("expected revoked claim, got {other:?}"),
    }
    match store.claim_unread("dev-agent", &second, "t5").unwrap() {
        ClaimOutcome::Messages(messages) => assert_eq!(messages[0].subject, "review"),
        other => panic!("expected requeued message for new host, got {other:?}"),
    }
    assert_eq!(
        store.delivery_counts("dev-agent").unwrap(),
        DeliveryCounts {
            unread: 0,
            claimed: 1,
            needs_human: 0,
        }
    );

    assert!(
        store
            .claim_unread("dev-agent", &hash("unknown"), "t6")
            .unwrap()
            .is_invalid_token()
    );
}

#[test]
fn revoke_token_requeues_claimed_mail_and_ack_is_owner_scoped() {
    let store = SqliteStore::open_in_memory().unwrap();
    let alice = hash("alice");
    let bob = hash("bob");
    store.assume_role("alice", &alice, "t0").unwrap();
    store.assume_role("bob", &bob, "t0").unwrap();

    let sent_a = store
        .insert_message(message("bob", "alice", "one", "first"), "t1")
        .unwrap()
        .unwrap();
    let sent_b = store
        .insert_message(message("bob", "alice", "two", "second"), "t1")
        .unwrap()
        .unwrap();

    match store.claim_unread("alice", &alice, "t2").unwrap() {
        ClaimOutcome::Messages(messages) => assert_eq!(messages.len(), 2),
        other => panic!("expected messages, got {other:?}"),
    }
    assert_eq!(store.ack("bob", &bob, &[sent_a.id], "t3").unwrap(), 0);
    assert_eq!(store.ack("alice", &bob, &[sent_a.id], "t3").unwrap(), 0);
    assert_eq!(store.ack("alice", &alice, &[sent_a.id], "t3").unwrap(), 1);
    assert_eq!(store.ack("alice", &alice, &[sent_a.id], "t4").unwrap(), 0);

    assert_eq!(store.revoke_token(&alice, "t5").unwrap().as_deref(), Some("alice"));
    assert_eq!(store.ack("alice", &alice, &[sent_b.id], "t6").unwrap(), 0);
    assert_eq!(store.delivery_counts("alice").unwrap().unread, 1);
    assert_eq!(store.delivery_counts("alice").unwrap().claimed, 0);
}

#[test]
fn broadcast_expands_to_roles_except_sender_and_reads_filter() {
    let store = SqliteStore::open_in_memory().unwrap();
    for role in ["alice", "bob", "carol"] {
        store.assume_role(role, &hash(role), "t0").unwrap();
    }

    let broadcast = store
        .insert_message(message("alice", "*", "announcement", "all hands"), "t1")
        .unwrap()
        .unwrap();
    assert_eq!(broadcast.recipients, vec!["bob", "carol"]);
    assert_eq!(store.read_messages("alice", None, 50, None).unwrap().len(), 0);
    assert_eq!(store.read_messages("bob", None, 50, None).unwrap().len(), 1);

    let first = store
        .insert_message(message("alice", "bob", "first", "100% done"), "t2")
        .unwrap()
        .unwrap();
    store
        .insert_message(message("alice", "bob", "second", "under_score"), "t3")
        .unwrap();

    assert_eq!(store.read_messages("bob", Some(first.id), 50, None).unwrap().len(), 1);
    assert_eq!(store.read_messages("bob", None, 2, None).unwrap().len(), 2);
    let literal = store.read_messages("bob", None, 50, Some("100%")).unwrap();
    assert_eq!(literal.len(), 1);
    assert_eq!(literal[0].message.subject, "first");
    assert_eq!(store.read_messages("bob", None, 50, Some("under_")).unwrap().len(), 1);

    assert_eq!(store.roles().unwrap(), vec!["alice", "bob", "carol"]);
    assert_eq!(store.unread_count("bob").unwrap(), 3);
}

#[test]
fn needs_human_deliveries_are_visible_but_not_claimed() {
    let store = SqliteStore::open_in_memory().unwrap();
    let alice = hash("alice");
    store.assume_role("alice", &alice, "t0").unwrap();

    store
        .insert_message(
            NewMessage {
                token_hash: None,
                from_role: "bob",
                to_role: "alice",
                subject: "loop",
                body: "held",
                reply_to: None,
                hop: 7,
                mode: DeliveryMode::NeedsHuman,
            },
            "t1",
        )
        .unwrap();

    match store.claim_unread("alice", &alice, "t2").unwrap() {
        ClaimOutcome::Empty => {}
        other => panic!("needs_human mail must not be claimed, got {other:?}"),
    }
    let entries = store.read_messages("alice", None, 50, None).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].state, DeliveryState::NeedsHuman);
    assert_eq!(store.delivery_counts("alice").unwrap().needs_human, 1);
}

#[test]
fn insert_message_rejects_revoked_token_atomically() {
    let store = SqliteStore::open_in_memory().unwrap();
    let token = hash("revoked-send");
    store.assume_role("alice", &token, "t0").unwrap();

    let first = store
        .insert_message(
            NewMessage {
                token_hash: Some(&token),
                ..message("alice", "bob", "one", "ok")
            },
            "t1",
        )
        .unwrap()
        .expect("active token should send");
    assert_eq!(first.recipients, vec!["bob"]);

    store.revoke_token(&token, "t2").unwrap();
    let after = store
        .insert_message(
            NewMessage {
                token_hash: Some(&token),
                ..message("alice", "bob", "two", "nope")
            },
            "t3",
        )
        .unwrap();
    assert!(after.is_none());
    assert_eq!(store.read_messages("bob", None, 50, None).unwrap().len(), 1);
}

#[test]
fn invalid_delivery_state_is_reported() {
    let path = temp_db_path("invalid");
    {
        let store = SqliteStore::open(&path).unwrap();
        store.assume_role("alice", &hash("alice"), "t0").unwrap();
        store.insert_message(message("bob", "alice", "hi", "there"), "t1").unwrap();
    }
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute("UPDATE deliveries SET state = 'bogus'", []).unwrap();
    drop(raw);

    let store = SqliteStore::open(&path).unwrap();
    match store.read_messages("alice", None, 50, None) {
        Err(StoreError::InvalidDeliveryState(state)) => assert_eq!(state, "bogus"),
        other => panic!("expected invalid delivery state, got {other:?}"),
    }
    drop(store);
    remove_db(&path);
}

#[test]
fn idle_tokens_expire_and_requeue_claimed_mail() {
    let store = SqliteStore::open_in_memory().unwrap();
    let alice = hash("expire");
    store.assume_role("alice", &alice, "2026-01-01T00:00:00+00:00").unwrap();
    let sent = store
        .insert_message(message("bob", "alice", "ping", "hello"), "2026-01-01T00:00:00+00:00")
        .unwrap()
        .unwrap();
    match store.claim_unread("alice", &alice, "2026-01-01T00:00:01+00:00").unwrap() {
        ClaimOutcome::Messages(messages) => assert_eq!(messages[0].id, sent.id),
        other => panic!("expected claimed mail, got {other:?}"),
    }

    assert!(store.touch_token(&alice, "2026-01-01T00:00:30+00:00").unwrap());
    assert!(
        store
            .expire_stale_tokens("2026-01-01T00:00:15+00:00", "2026-01-01T00:00:45+00:00")
            .unwrap()
            .is_empty()
    );
    assert!(!store.token_status(&alice).unwrap().unwrap().revoked);

    assert_eq!(
        store
            .expire_stale_tokens("2026-01-01T00:00:45+00:00", "2026-01-01T00:01:00+00:00")
            .unwrap(),
        vec!["alice"]
    );
    assert!(store.token_status(&alice).unwrap().unwrap().revoked);
    let counts = store.delivery_counts("alice").unwrap();
    assert_eq!(counts.unread, 1);
    assert_eq!(counts.claimed, 0);
}

#[test]
fn migrates_tokens_table_without_last_seen_at() {
    let path = temp_db_path("migrate");
    {
        let raw = rusqlite::Connection::open(&path).unwrap();
        raw.execute_batch(
            "CREATE TABLE tokens (token_hash BLOB PRIMARY KEY NOT NULL, role TEXT NOT NULL, issued_at TEXT NOT NULL, revoked_at TEXT)",
        )
        .unwrap();
    }

    let store = SqliteStore::open(&path).unwrap();
    let token = hash("legacy");
    store.assume_role("legacy", &token, "t0").unwrap();
    assert!(store.touch_token(&token, "t1").unwrap());
    drop(store);
    remove_db(&path);
}

#[test]
fn second_open_is_refused_while_first_holds_lock() {
    let path = temp_db_path("lock");
    let first = SqliteStore::open(&path).unwrap();
    match SqliteStore::open(&path) {
        Err(StoreError::StoreInUse(_)) => {}
        Err(other) => panic!("second open returned unexpected error: {other}"),
        Ok(_) => panic!("second open should be refused"),
    }
    drop(first);
    let second = SqliteStore::open(&path).unwrap();
    drop(second);
    remove_db(&path);
}

#[test]
fn in_memory_stores_never_take_a_lock() {
    let first = SqliteStore::open_in_memory().unwrap();
    let second = SqliteStore::open_in_memory().unwrap();
    drop((first, second));
}

#[test]
fn lock_files_do_not_collide_for_shared_stems() {
    let sqlite_path = temp_db_path("stem");
    let db_path = sqlite_path.with_extension("db");
    let first = SqliteStore::open(&sqlite_path).unwrap();
    let second = SqliteStore::open(&db_path).unwrap();
    drop((first, second));
    remove_db(&sqlite_path);
    remove_db(&db_path);
}

#[test]
fn requeue_needs_human_makes_mail_claimable() {
    let store = SqliteStore::open_in_memory().unwrap();
    let alice = hash("requeue");
    store.assume_role("alice", &alice, "t0").unwrap();
    store
        .insert_message(
            NewMessage {
                token_hash: None,
                from_role: "bob",
                to_role: "alice",
                subject: "loop",
                body: "held",
                reply_to: None,
                hop: 7,
                mode: DeliveryMode::NeedsHuman,
            },
            "t1",
        )
        .unwrap();
    assert_eq!(store.requeue_needs_human("alice").unwrap(), 1);
    match store.claim_unread("alice", &alice, "t2").unwrap() {
        ClaimOutcome::Messages(messages) => assert_eq!(messages.len(), 1),
        other => panic!("expected requeued mail, got {other:?}"),
    }
}

trait ClaimOutcomeExt {
    fn is_invalid_token(&self) -> bool;
}

impl ClaimOutcomeExt for ClaimOutcome {
    fn is_invalid_token(&self) -> bool {
        match self {
            ClaimOutcome::InvalidToken => true,
            ClaimOutcome::Messages(_) | ClaimOutcome::Empty | ClaimOutcome::Revoked => false,
        }
    }
}
