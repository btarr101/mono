mod common;

use std::{
    thread::sleep,
    time::{Duration, Instant},
};

use common::McpClient;
use serde_json::{Value, json};

const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";

async fn wait_for_health(http: &reqwest::Client, base: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(response) = http.get(format!("{base}/api/health")).send().await {
            if response.status().is_success() {
                return;
            }
        }
        assert!(Instant::now() < deadline, "combined service never became healthy");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn wait_for_pending_seat(client: &mut McpClient, game_id: &str) -> Option<u64> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let metadata = client.call("get_game", json!({ "game_id": game_id }));
        if let Some(seat) = metadata["pending_seat"].as_u64() {
            return Some(seat);
        }
        if metadata["status"] != "running" {
            return None;
        }
        assert!(
            Instant::now() < deadline,
            "combined service game never presented a pending action: {metadata}"
        );
        sleep(Duration::from_millis(10));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn combined_mode_shares_live_games_between_mcp_and_web() {
    let (mut mcp, base) = McpClient::start_all();
    let http = reqwest::Client::new();
    wait_for_health(&http, &base).await;

    mcp.initialize();

    let login = http
        .post(format!("{base}/api/auth/login"))
        .json(&json!({ "username": "admin", "password": "secret" }))
        .send()
        .await
        .unwrap();
    assert!(login.status().is_success());
    let admin_cookie = login
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();

    // Create a game through the browser/HTTP admin API (background job; poll until ready).
    let create = http
        .post(format!("{base}/api/games"))
        .header("cookie", &admin_cookie)
        .header("x-ak-admin", "1")
        .json(&json!({
            "decks": [DECK, DECK],
            "player_names": ["Alice", "Bob"],
            "table_talk": "off",
            "max_turns": 2
        }))
        .send()
        .await
        .unwrap();
    assert!(create.status().is_success());
    let started: Value = create.json().await.unwrap();
    let game_id = started["game_id"].as_str().unwrap().to_owned();
    let deadline = Instant::now() + Duration::from_secs(10);
    let created: Value = loop {
        let status: Value = http
            .get(format!("{base}/api/games/{game_id}/creation"))
            .header("cookie", &admin_cookie)
            .header("x-ak-admin", "1")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        match status["state"].as_str().unwrap_or("") {
            "ready" => break status,
            "failed" => panic!("create failed: {status}"),
            "creating" => {}
            other => panic!("unexpected create state {other}: {status}"),
        }
        assert!(Instant::now() < deadline, "create timed out: {status}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    let seat_tokens = created["seat_tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|token| token.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();

    // MCP sees the same live game created by the web adapter.
    let metadata = mcp.call("get_game", json!({ "game_id": game_id }));
    assert_eq!(metadata["game_id"], game_id.as_str());
    assert_eq!(metadata["seats"][0]["player_name"], "Alice");
    assert_eq!(metadata["seats"][1]["player_name"], "Bob");

    let pending_seat = wait_for_pending_seat(&mut mcp, &game_id).expect("pending decision");
    let seat_state = mcp.call(
        "get_game_state",
        json!({ "game_id": game_id, "token": seat_tokens[pending_seat as usize] }),
    );
    assert_eq!(seat_state["view"], "seat");
    assert_eq!(seat_state["state"]["seat"], pending_seat);

    // A watched browser sees the same omniscient live state.
    let watch = http.post(format!("{base}/api/games/{game_id}/watch")).send().await.unwrap();
    assert!(watch.status().is_success());
    let watch_cookie = watch
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let state: Value = http
        .get(format!("{base}/api/games/{game_id}/state"))
        .header("cookie", &watch_cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(state["view"], "full");
    assert_eq!(state["state"]["public"]["players"].as_array().unwrap().len(), 2);
    assert_eq!(state["state"]["pending_game_action"]["seat"], pending_seat);

    // Thoughts recorded through MCP land in the same timeline the web reads.
    let thought_text = "combined service thought";
    let recorded = mcp.call(
        "record_thought",
        json!({ "seat_token": seat_tokens[0], "text": thought_text }),
    );
    assert_eq!(recorded["text"], thought_text);
    let history: Value = http
        .get(format!("{base}/api/games/{game_id}/history?limit=50"))
        .header("cookie", &watch_cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        history.to_string().contains(thought_text),
        "web history should include MCP-recorded thought: {history}"
    );

    // Admin action from the web ends the same game MCP agents are acting on.
    let end = http
        .post(format!("{base}/api/games/{game_id}/admin/end"))
        .header("cookie", &admin_cookie)
        .header("x-ak-admin", "1")
        .send()
        .await
        .unwrap();
    assert!(end.status().is_success());
    let ended = mcp.call("get_game", json!({ "game_id": game_id }));
    assert_eq!(ended["status"], "aborted");
    assert_eq!(ended["error"], "ended by admin");

    let status = mcp.close_and_wait();
    assert!(status.success(), "combined service exited with {status}");
}
