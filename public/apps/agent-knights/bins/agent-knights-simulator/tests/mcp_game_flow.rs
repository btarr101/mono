mod common;

use std::{
    thread::sleep,
    time::{Duration, Instant},
};

use common::McpClient;
use serde_json::{Value, json};

const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";

fn default_action_payload(choices: &Value) -> Value {
    match choices["kind"].as_str().unwrap_or("") {
        "priority" => {
            let actions = choices["actions"].as_array().unwrap();
            let index = actions
                .iter()
                .find(|action| action["kind"] == "pass_priority")
                .or_else(|| actions.first())
                .and_then(|action| action["index"].as_u64())
                .unwrap_or(0);
            json!({ "action_index": index })
        }
        "boolean" => json!({ "kind": "boolean", "value": false }),
        "number" => json!({ "kind": "number", "value": choices["min"].as_u64().unwrap_or(0) }),
        "text" => json!({ "kind": "text", "text": choices["initial_value"].as_str().unwrap_or("") }),
        "objects" => {
            let min = choices["min"].as_u64().unwrap_or(0) as usize;
            let object_ids: Vec<u64> = choices["candidates"]
                .as_array()
                .map(|candidates| {
                    candidates
                        .iter()
                        .filter(|candidate| candidate["legal"] == true)
                        .filter_map(|candidate| candidate["object_id"].as_u64())
                        .take(min)
                        .collect()
                })
                .unwrap_or_default();
            json!({ "kind": "objects", "object_ids": object_ids })
        }
        "options" => {
            let min = choices["min"].as_u64().unwrap_or(0) as usize;
            let indices: Vec<u64> = choices["options"]
                .as_array()
                .map(|options| {
                    options
                        .iter()
                        .filter(|option| option["legal"] == true)
                        .filter_map(|option| option["index"].as_u64())
                        .take(min)
                        .collect()
                })
                .unwrap_or_default();
            json!({ "kind": "options", "indices": indices })
        }
        "order" => {
            let object_ids: Vec<u64> = choices["items"]
                .as_array()
                .map(|items| items.iter().filter_map(|item| item["object_id"].as_u64()).collect())
                .unwrap_or_default();
            json!({ "kind": "objects", "object_ids": object_ids })
        }
        "attackers" => json!({ "kind": "attackers", "attackers": [] }),
        "blockers" => json!({ "kind": "blockers", "blockers": [] }),
        "distribution" => json!({ "kind": "distribution", "distribution": [] }),
        "colors" => {
            let count = choices["count"].as_u64().unwrap_or(0) as usize;
            let available: Vec<String> = choices["available_colors"]
                .as_array()
                .map(|colors| colors.iter().filter_map(|color| color.as_str().map(str::to_owned)).collect())
                .unwrap_or_default();
            let mut colors = Vec::with_capacity(count);
            for index in 0..count {
                if let Some(color) = available.get(index).or_else(|| available.first()) {
                    colors.push(color.clone());
                }
            }
            json!({ "kind": "colors", "colors": colors })
        }
        "counters" => json!({ "kind": "counters", "counters": [] }),
        "partition" => json!({ "kind": "partition", "object_ids": [] }),
        "proliferate" => json!({ "kind": "proliferate", "permanents": [], "players": [] }),
        "targets" => {
            let mut targets = Vec::new();
            if let Some(requirements) = choices["requirements"].as_array() {
                for requirement in requirements {
                    let min = requirement["min_targets"].as_u64().unwrap_or(0) as usize;
                    let legal = requirement["legal_targets"].as_array();
                    for index in 0..min {
                        let Some(target) = legal.and_then(|targets| targets.get(index)) else {
                            break;
                        };
                        match target["kind"].as_str().unwrap_or("") {
                            "player" => targets.push(json!({ "kind": "player", "seat": target["seat"] })),
                            "object" => targets.push(json!({ "kind": "object", "object_id": target["object_id"] })),
                            _ => {}
                        }
                    }
                }
            }
            json!({ "kind": "targets", "targets": targets })
        }
        "mana_payment" => json!({ "kind": "mana_payment", "action": "cancel", "source": null, "ability_index": null }),
        other => panic!("unexpected action choice kind {other}: {choices}"),
    }
}

fn wait_for_pending_seat(client: &mut McpClient, game_id: &str) -> Option<u64> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let metadata = client.call("get_game", json!({ "game_id": game_id }));
        if let Some(seat) = metadata["pending_seat"].as_u64() {
            return Some(seat);
        }
        if metadata["status"] != "running" {
            return None;
        }
        assert!(Instant::now() < deadline, "game never presented a pending action: {metadata}");
        sleep(Duration::from_millis(10));
    }
}

#[test]
fn mcp_process_plays_a_short_game_and_enforces_token_scopes() {
    let mut client = McpClient::start();
    client.initialize();

    let created = client.call(
        "create_game",
        json!({
            "decks": [DECK, DECK, DECK, DECK],
            "player_names": ["Alice", "Bob", "Carol", "Dave"],
            "base_seed": 7,
            "max_turns": 1,
            "message_timeout_ms": 30000
        }),
    );
    let game_id = created["game_id"].as_str().unwrap().to_owned();
    let tokens: Vec<String> = created["seat_tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|token| token.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(tokens.len(), 4);
    let seat_zero = tokens[0].clone();
    let seat_one = tokens[1].clone();
    let spectator = created["spectator_token"].as_str().unwrap().to_owned();
    let admin = created["admin_token"].as_str().unwrap().to_owned();

    let listed = client.call("list_games", json!({}));
    assert_eq!(listed["total"], 1);
    assert_eq!(listed["games"][0]["game_id"], game_id.as_str());

    let metadata = client.call("get_game", json!({ "game_id": game_id }));
    assert_eq!(metadata["status"], "running");

    let public_state = client.call("get_game_state", json!({ "game_id": game_id }));
    assert_eq!(public_state["view"], "public");
    let seat_state = client.call("get_game_state", json!({ "game_id": game_id, "token": seat_zero }));
    assert_eq!(seat_state["view"], "seat");
    assert_eq!(seat_state["state"]["seat"], 0);
    for token in [&spectator, &admin] {
        let full_state = client.call("get_game_state", json!({ "game_id": game_id, "token": token }));
        assert_eq!(full_state["view"], "full");
    }

    let public_history = client.call("get_game_history", json!({ "game_id": game_id, "limit": 20 }));
    assert!(public_history["events"].is_array());

    let thought = client.call("record_thought", json!({ "seat_token": seat_zero, "text": "I like plains" }));
    assert_eq!(thought["text"], "I like plains");
    let thoughts = client.call("get_thoughts", json!({ "seat_token": seat_zero, "limit": 10 }));
    assert_eq!(thoughts["thoughts"].as_array().unwrap().len(), 1);
    let other_thoughts = client.call("get_thoughts", json!({ "seat_token": seat_one, "limit": 10 }));
    assert!(other_thoughts["thoughts"].as_array().unwrap().is_empty());

    let pending_seat = wait_for_pending_seat(&mut client, &game_id).expect("pending decision");
    let watcher_seat = (pending_seat + 1) % tokens.len() as u64;
    let watcher_token = &tokens[watcher_seat as usize];

    let bootstrap = client.call(
        "get_game_updates",
        json!({
            "game_id": game_id,
            "seat_token": watcher_token,
            "timeout_ms": 1000
        }),
    );
    let base_cursor = bootstrap["cursor"].as_u64().unwrap();

    let timed_out = client.call(
        "get_game_updates",
        json!({
            "game_id": game_id,
            "seat_token": watcher_token,
            "cursor": base_cursor,
            "timeout_ms": 50
        }),
    );
    assert_eq!(timed_out["cursor"], base_cursor);
    assert!(timed_out["events"].as_array().unwrap().is_empty());

    let message = client.call(
        "send_game_message",
        json!({ "game_id": game_id, "seat_token": seat_zero, "text": "hello table" }),
    );
    assert_eq!(message["message_id"], 1);

    let delivered = client.call(
        "get_game_updates",
        json!({
            "game_id": game_id,
            "seat_token": watcher_token,
            "cursor": base_cursor,
            "timeout_ms": 1000
        }),
    );
    assert!(delivered["cursor"].as_u64().unwrap() > base_cursor);
    assert!(
        delivered["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["kind"] == "message_posted")
    );

    let messages = client.call("get_game_messages", json!({ "game_id": game_id, "limit": 1 }));
    assert_eq!(messages["messages"].as_array().unwrap().len(), 1);
    assert_eq!(messages["round"]["current_responder"], 1);
    let after = client.call("get_game_messages", json!({ "game_id": game_id, "after": 1, "limit": 10 }));
    assert!(after["messages"].as_array().unwrap().is_empty());

    loop {
        let messages = client.call("get_game_messages", json!({ "game_id": game_id, "limit": 1 }));
        let responder = match messages["round"].get("current_responder").and_then(Value::as_u64) {
            Some(responder) => responder as usize,
            None => break,
        };
        let pass = client.call(
            "pass_game_message_priority",
            json!({ "game_id": game_id, "seat_token": tokens[responder] }),
        );
        if pass["state"] == "closed" {
            break;
        }
    }
    let closed_round = client.call("get_game_messages", json!({ "game_id": game_id, "limit": 1 }));
    assert_eq!(closed_round["round"], Value::Null);

    let mut cursors: Vec<Option<u64>> = vec![None; tokens.len()];
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut submissions = 0usize;
    let terminal = loop {
        let metadata = client.call("get_game", json!({ "game_id": game_id }));
        if metadata["status"] != "running" {
            break metadata;
        }
        assert!(Instant::now() < deadline, "process game did not finish in time: {metadata}");
        let mut progressed = false;
        'seats: for (seat_index, token) in tokens.iter().enumerate() {
            let updates = client.call(
                "get_game_updates",
                json!({
                    "game_id": game_id,
                    "seat_token": token,
                    "cursor": cursors[seat_index],
                    "timeout_ms": 50
                }),
            );
            cursors[seat_index] = updates["cursor"].as_u64();
            for event in updates["events"].as_array().unwrap() {
                match event["kind"].as_str().unwrap_or("") {
                    "game_action_pending" => {
                        let actions = client.call("get_game_actions", json!({ "game_id": game_id, "seat_token": token }));
                        if actions["state"] == "pending" {
                            let action_id = actions["action"]["action_id"].as_str().unwrap().to_owned();
                            let payload = default_action_payload(&actions["action"]["choices"]);
                            let submitted = client.call(
                                "submit_game_action",
                                json!({
                                    "game_id": game_id,
                                    "seat_token": token,
                                    "action_id": action_id,
                                    "action": payload,
                                    "thought": "smoke test action"
                                }),
                            );
                            assert_eq!(submitted["outcome"]["action_id"], action_id.as_str());
                            submissions += 1;
                            progressed = true;
                            break 'seats;
                        }
                    }
                    "message_priority" => {
                        client.call(
                            "pass_game_message_priority",
                            json!({ "game_id": game_id, "seat_token": token }),
                        );
                        progressed = true;
                        break 'seats;
                    }
                    _ => {}
                }
            }
        }
        if !progressed {
            for token in &tokens {
                let actions = client.call("get_game_actions", json!({ "game_id": game_id, "seat_token": token }));
                if actions["state"] == "pending" {
                    let action_id = actions["action"]["action_id"].as_str().unwrap().to_owned();
                    let payload = default_action_payload(&actions["action"]["choices"]);
                    client.call(
                        "submit_game_action",
                        json!({
                            "game_id": game_id,
                            "seat_token": token,
                            "action_id": action_id,
                            "action": payload,
                            "thought": "smoke test action"
                        }),
                    );
                    submissions += 1;
                    progressed = true;
                    break;
                }
            }
        }
        if !progressed {
            sleep(Duration::from_millis(10));
        }
    };
    assert!(submissions > 0, "expected at least one submitted action");
    assert_ne!(terminal["status"], "running");

    let public_history = client.call("get_game_history", json!({ "game_id": game_id, "limit": 200 }));
    assert!(
        !public_history["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["payload"]["type"] == "thought_recorded")
    );
    let seat_history = client.call(
        "get_game_history",
        json!({ "game_id": game_id, "token": seat_zero, "limit": 200 }),
    );
    assert!(
        seat_history["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["payload"]["type"] == "thought_recorded" && event["payload"]["text"] == "I like plains")
    );
    let spectator_history = client.call(
        "get_game_history",
        json!({ "game_id": game_id, "token": spectator, "limit": 200 }),
    );
    assert!(
        spectator_history["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["payload"]["type"] == "thought_recorded")
    );

    let second = client.call(
        "create_game",
        json!({
            "decks": [DECK, DECK],
            "base_seed": 11,
            "max_turns": 1,
            "message_timeout_ms": 30000
        }),
    );
    let second_game_id = second["game_id"].as_str().unwrap();
    let second_seat = second["seat_tokens"][0].as_str().unwrap();
    let second_spectator = second["spectator_token"].as_str().unwrap();

    let cross_game = client.call_error("get_game_state", json!({ "game_id": game_id, "token": second_seat }));
    assert!(cross_game.contains("token scope"), "{cross_game}");

    let cross_role = client.call_error(
        "get_game_actions",
        json!({ "game_id": second_game_id, "seat_token": spectator }),
    );
    assert!(cross_role.contains("token scope"), "{cross_role}");

    let bad_token = client.call_error("get_game_state", json!({ "game_id": second_game_id, "token": "not-a-jwt" }));
    assert!(bad_token.contains("invalid token"), "{bad_token}");

    let second_full = client.call(
        "get_game_state",
        json!({ "game_id": second_game_id, "token": second_spectator }),
    );
    assert_eq!(second_full["view"], "full");

    let status = client.close_and_wait();
    assert!(status.success(), "server exited with {status}");
}
