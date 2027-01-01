mod common;

use std::{
    path::Path,
    thread::sleep,
    time::{Duration, Instant},
};

use common::{DECK, McpClient, temp_dir, wait_for_pending_seat, wait_until};
use serde_json::{Value, json};

fn wait_for_persisted_pending(path: &Path, game_id: &str, pending_seat: u64) {
    wait_until(
        || {
            let Ok(connection) = rusqlite::Connection::open(path) else {
                return false;
            };
            let Ok(metadata_json) =
                connection.query_row("SELECT metadata_json FROM games WHERE game_id = ?1", [game_id], |row| {
                    row.get::<_, String>(0)
                })
            else {
                return false;
            };
            let Ok(metadata) = serde_json::from_str::<Value>(&metadata_json) else {
                return false;
            };
            metadata["pending_seat"].as_u64() == Some(pending_seat)
        },
        Duration::from_secs(5),
        "decision metadata was not persisted before shutdown",
    );
}

fn wait_for_resume_ready(client: &mut McpClient, game_id: &str) -> Value {
    let mut status = client.call("resume_game", json!({ "game_id": game_id }));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match status["state"].as_str().unwrap_or("") {
            "ready" => return status,
            "failed" => panic!("resume failed: {status}"),
            "resuming" => {}
            other => panic!("unexpected resume state {other}: {status}"),
        }
        assert!(Instant::now() < deadline, "resume timed out: {status}");
        sleep(Duration::from_millis(10));
        status = client.call("get_resume_status", json!({ "game_id": game_id }));
    }
}

#[test]
fn mcp_process_resumes_persisted_game_across_restart() {
    let dir = temp_dir("agent-knights-mcp-resume");
    let mut client = McpClient::start_in(dir.clone());
    client.initialize();

    let created = client.create_game_wait(json!({
        "decks": [DECK, DECK],
        "player_names": ["Alice", "Bob"],
        "base_seed": 7,
        "max_turns": 2,
        "message_timeout_ms": 30000
    }));
    let game_id = created["game_id"].as_str().unwrap().to_owned();
    let tokens: Vec<String> = created["seat_tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|token| token.as_str().unwrap().to_owned())
        .collect();
    let spectator = created["spectator_token"].as_str().unwrap().to_owned();
    let pending_seat = wait_for_pending_seat(&mut client, &game_id).expect("game left running state");
    wait_for_persisted_pending(&dir.join("store.sqlite"), &game_id, pending_seat);

    let metadata_before = client.call("get_game", json!({ "game_id": game_id }));
    assert_eq!(metadata_before["status"], "running");
    assert_eq!(metadata_before["pending_seat"], pending_seat);

    client.call("record_thought", json!({ "seat_token": tokens[0], "text": "persist me" }));
    let message = client.call(
        "send_game_message",
        json!({ "game_id": game_id, "seat_token": tokens[0], "text": "hello across restart" }),
    );
    assert_eq!(message["message_id"], 1);

    let actions_before = client.call(
        "get_game_actions",
        json!({ "game_id": game_id, "seat_token": tokens[pending_seat as usize] }),
    );
    assert_eq!(actions_before["state"], "pending");
    let old_action_id = actions_before["action"]["action_id"].as_str().unwrap().to_owned();

    let history_before = client.call(
        "get_game_history",
        json!({ "game_id": game_id, "token": spectator, "limit": 200 }),
    );
    let history_total = history_before["total"].as_u64().unwrap();

    let updates_before = client.call(
        "get_game_updates",
        json!({
            "game_id": game_id,
            "seat_token": tokens[pending_seat as usize],
            "timeout_ms": 50
        }),
    );
    let old_cursor = updates_before["cursor"].as_str().expect("cursor is a decimal string").to_owned();
    assert!(
        updates_before["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["kind"] == "game_action_pending")
    );

    let status = client.close_and_wait();
    assert!(status.success(), "server exited with {status}");

    let mut resumed_client = McpClient::start_in(dir.clone());
    resumed_client.initialize();
    let listed = resumed_client.call("list_games", json!({}));
    assert_eq!(listed["total"], 1);
    assert_eq!(listed["games"][0]["game_id"], game_id.as_str());
    assert_eq!(listed["games"][0]["status"], "running");

    let persisted = resumed_client.call("get_game", json!({ "game_id": game_id }));
    assert_eq!(persisted["status"], "running");
    assert_eq!(persisted["pending_seat"], pending_seat);

    let not_live = resumed_client.call_error("get_game_state", json!({ "game_id": game_id, "token": tokens[0] }));
    assert!(not_live.contains("not found"), "{not_live}");

    let resumed = wait_for_resume_ready(&mut resumed_client, &game_id);
    assert_eq!(resumed["game_id"], game_id.as_str());
    assert_eq!(resumed["state"], "ready");
    assert_eq!(resumed["phase"], "ready");
    assert_eq!(resumed["replayed_actions"], resumed["total_actions"]);
    assert_eq!(resumed["progress_percent"], 100);
    assert_eq!(resumed["metadata"]["status"], "running");
    let status_check = resumed_client.call("get_resume_status", json!({ "game_id": game_id }));
    assert_eq!(status_check["state"], "ready");
    assert_eq!(status_check["progress_percent"], 100);
    assert!(status_check["seat_tokens"].is_array());
    let fresh_tokens: Vec<String> = resumed["seat_tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|token| token.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(fresh_tokens.len(), 2);
    let fresh_spectator = resumed["spectator_token"].as_str().unwrap().to_owned();

    // Old tokens remain valid because the server uses the persistent signing secret.
    let old_token_state = resumed_client.call("get_game_state", json!({ "game_id": game_id, "token": tokens[0] }));
    assert_eq!(old_token_state["view"], "seat");
    let fresh_pending_state = resumed_client.call(
        "get_game_state",
        json!({ "game_id": game_id, "token": fresh_tokens[pending_seat as usize] }),
    );
    assert_eq!(fresh_pending_state["view"], "seat");
    assert_eq!(fresh_pending_state["state"]["seat"], pending_seat);
    let public_state = resumed_client.call("get_game_state", json!({ "game_id": game_id }));
    assert_eq!(public_state["view"], "public");

    let history_after = resumed_client.call(
        "get_game_history",
        json!({ "game_id": game_id, "token": fresh_spectator, "limit": 200 }),
    );
    assert_eq!(
        history_after["total"].as_u64().unwrap(),
        history_total,
        "resume must not duplicate persisted history"
    );

    let thoughts = resumed_client.call("get_thoughts", json!({ "seat_token": tokens[0], "limit": 10 }));
    assert_eq!(thoughts["thoughts"].as_array().unwrap().len(), 1);
    assert_eq!(thoughts["thoughts"][0]["text"], "persist me");

    let messages = resumed_client.call("get_game_messages", json!({ "game_id": game_id, "token": fresh_spectator }));
    assert_eq!(messages["messages"].as_array().unwrap().len(), 1);
    assert_eq!(messages["messages"][0]["text"], "hello across restart");
    assert_eq!(messages["round"], Value::Null);

    let updates_after = resumed_client.call(
        "get_game_updates",
        json!({
            "game_id": game_id,
            "seat_token": tokens[pending_seat as usize],
            "cursor": old_cursor.clone(),
            "timeout_ms": 100
        }),
    );
    assert_ne!(updates_after["cursor"].as_str().unwrap(), old_cursor.as_str());
    assert!(
        updates_after["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["kind"] == "game_action_pending"),
        "stale cursor should resync to the replayed pending action: {updates_after}"
    );

    let actions_after = resumed_client.call(
        "get_game_actions",
        json!({ "game_id": game_id, "seat_token": fresh_tokens[pending_seat as usize] }),
    );
    assert_eq!(actions_after["state"], "pending");
    let stale_error = resumed_client.call_error(
        "submit_game_action",
        json!({
            "game_id": game_id,
            "seat_token": fresh_tokens[pending_seat as usize],
            "action_id": old_action_id,
            "action": { "action_index": 0 }
        }),
    );
    assert!(stale_error.contains("stale"), "{stale_error}");

    let status = resumed_client.close_and_wait();
    assert!(status.success(), "server exited with {status}");
    let _ = std::fs::remove_dir_all(&dir);
}
