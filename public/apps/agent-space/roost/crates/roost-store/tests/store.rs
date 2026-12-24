use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use roost_core::prelude::*;
use roost_store::prelude::*;
use serde_json::json;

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

fn agent(id: &str, role: Option<&str>) -> NewAgent {
    NewAgent {
        id: id.to_owned(),
        display_name: id.to_owned(),
        role: role.map(str::to_owned),
        instructions: None,
        workspace: ".".to_owned(),
        profile: None,
        model: None,
        autostart: false,
    }
}

fn notification(agent_id: &str, title: &str, body: &str, dedupe_key: Option<&str>) -> NewNotification {
    NewNotification {
        agent_id: agent_id.to_owned(),
        source: "test".to_owned(),
        kind: "message".to_owned(),
        title: title.to_owned(),
        body: body.to_owned(),
        payload: json!({}),
        coalesce_key: None,
        dedupe_key: dedupe_key.map(str::to_owned),
    }
}

#[test]
fn temp_file_store_reopens_and_keeps_data() {
    let path = temp_db_path("reopen");
    {
        let store = SqliteStore::open(&path).unwrap();
        store.insert_agent(&agent("kiwi", Some("qa")), "t0").unwrap();
    }

    let reopened = SqliteStore::open(&path).unwrap();
    let found = reopened.find_agent("kiwi").unwrap().unwrap();
    assert_eq!(found.role.as_deref(), Some("qa"));
    assert_eq!(
        reopened.find_agent_by_role("QA").unwrap().map(|agent| agent.id),
        Some("kiwi".to_owned())
    );
    drop(reopened);
    remove_db(&path);
}

#[test]
fn role_is_unique_across_managed_agents() {
    let store = SqliteStore::open_in_memory().unwrap();
    store.insert_agent(&agent("kiwi", Some("qa")), "t0").unwrap();
    let error = store
        .insert_agent(&agent("other", Some("QA")), "t1")
        .unwrap_err();
    assert!(error.to_string().contains("already assigned"));
    assert!(store.find_agent("other").unwrap().is_none());
}

#[test]
fn notifications_dedupe_on_agent_and_key() {
    let store = SqliteStore::open_in_memory().unwrap();
    store.insert_agent(&agent("kiwi", None), "t0").unwrap();
    let (first, duplicate) = store
        .insert_notification(&notification("kiwi", "hi", "body", Some("k1")), "t1")
        .unwrap();
    assert!(!duplicate);
    let (second, duplicate) = store
        .insert_notification(&notification("kiwi", "ignored", "body", Some("k1")), "t2")
        .unwrap();
    assert!(duplicate);
    assert_eq!(first.id, second.id);
    assert_eq!(store.queue_depth("kiwi").unwrap(), 1);
}

#[test]
fn batches_track_dispatch_completion_and_failure() {
    let store = SqliteStore::open_in_memory().unwrap();
    store.insert_agent(&agent("kiwi", None), "t0").unwrap();
    let (note, _) = store
        .insert_notification(&notification("kiwi", "hi", "body", None), "t1")
        .unwrap();
    let batch = store.create_batch("kiwi", &[note.id], &[note.id], "t2").unwrap();
    assert_eq!(store.queue_depth("kiwi").unwrap(), 0);
    let (pending, notes) = store.pending_batch("kiwi").unwrap().unwrap();
    assert_eq!(pending.id, batch.id);
    assert_eq!(notes.len(), 1);
    store.mark_batch_dispatched(batch.id, Some("1"), "t3").unwrap();
    assert_eq!(store.in_flight_batch("kiwi").unwrap().unwrap().id, batch.id);
    store.complete_batch(batch.id, "t4").unwrap();
    assert!(store.in_flight_batch("kiwi").unwrap().is_none());

    let (second, _) = store
        .insert_notification(&notification("kiwi", "retry", "body", None), "t5")
        .unwrap();
    let batch = store
        .create_batch("kiwi", &[second.id], &[second.id], "t6")
        .unwrap();
    store.mark_batch_dispatched(batch.id, None, "t7").unwrap();
    assert_eq!(store.fail_batch(batch.id, "boom", "t8").unwrap(), 1);
    assert_eq!(store.queue_depth("kiwi").unwrap(), 1);
    assert_eq!(store.notifications_for_agent("kiwi", 10).unwrap()[0].attempts, 1);
}

#[test]
fn deleting_agent_removes_its_work() {
    let store = SqliteStore::open_in_memory().unwrap();
    store.insert_agent(&agent("kiwi", None), "t0").unwrap();
    store
        .insert_notification(&notification("kiwi", "hi", "body", None), "t1")
        .unwrap();
    assert!(store.delete_agent("kiwi").unwrap());
    assert!(store.find_agent("kiwi").unwrap().is_none());
    assert_eq!(store.queue_depth("kiwi").unwrap(), 0);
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
