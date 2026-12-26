use std::{
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration as StdDuration, Instant, SystemTime, UNIX_EPOCH},
};

use agent_knights_core::prelude::*;
use agent_knights_game::SeatHandle;
use agent_knights_mtg::{EngineOutcome, EnginePlayer, EngineSnapshot, FakeEngineDriver, FakeEngineStep, RawGameEvent};
use agent_knights_simulator::{Simulator, SimulatorConfig, StoreConfig};
use agent_knights_web::{
    AdminAuth, AgentKnightsWeb, AllowedOrigins, CookieConfig, SameSitePolicy, WebConfig,
    tts::{TtsAdapter, TtsError, TtsRequest, TtsService, VoiceProfile},
};
use async_trait::async_trait;
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode, header},
    response::Response,
};
use chrono::Duration;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";
const SIGNING_SECRET: &[u8] = b"web-test-secret";

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../shared/agent-knights-mtg/tests/fixtures/cards_small.json")
}

fn config(store: StoreConfig) -> SimulatorConfig {
    SimulatorConfig::new(fixture_path())
        .with_token_config(TokenConfig::new(
            "agent-knights",
            SIGNING_SECRET.to_vec(),
            Duration::seconds(3600),
        ))
        .with_store(store)
        .with_default_max_turns(5)
        .with_default_message_timeout(Duration::seconds(30))
}

fn setup() -> GameSetup {
    GameSetup {
        seats: vec![
            SeatSetup {
                player_name: Some("Alice".to_owned()),
                ..SeatSetup::new(DECK)
            },
            SeatSetup {
                player_name: Some("Bob".to_owned()),
                ..SeatSetup::new(DECK)
            },
        ],
        base_seed: Some(7),
        max_turns: Some(5),
        message_timeout: None,
        action_timeout: None,
        table_talk: None,
        tts: None,
        priority_prompt_policy: None,
        simulator_revision: None,
        simulator_revision_segments: None,
        lazy_priority_seats: None,
    }
}

fn boolean_action(seat: SeatId) -> PendingGameAction {
    PendingGameAction::new(
        GameActionId::new(),
        seat,
        GameActionChoices::Boolean {
            description: "Accept?".to_owned(),
            can_accept: true,
            source: None,
            source_name: None,
        },
    )
}

fn raw_event(kind: &str, actor: SeatId, summary: &str) -> RawGameEvent {
    RawGameEvent {
        turn: 1,
        kind: kind.to_owned(),
        category: agent_knights_core::HistoryEventCategory::from_legacy_kind(kind),
        actor: Some(actor),
        object: Some(summary.to_owned()),
        source: None,
        summary: summary.to_owned(),
        amount: None,
        life: None,
    }
}

fn snapshot_with_hands(seats: usize) -> EngineSnapshot {
    EngineSnapshot {
        round: 1,
        turn: 1,
        phase: "main1".to_owned(),
        step: None,
        active_seat: Some(SeatId::from_index(0)),
        priority_seat: Some(SeatId::from_index(0)),
        players: (0..seats)
            .map(|index| {
                let seat = SeatId::from_index(index);
                EnginePlayer {
                    public: PublicPlayerState {
                        seat,
                        player_name: format!("Player {}", index + 1),
                        eliminated: false,
                        life: 40,
                        hand_size: 1,
                        library_size: 1,
                        graveyard: Vec::new(),
                        exile: Vec::new(),
                        command_zone: Vec::new(),
                        poison_counters: 0,
                        commander_damage: Vec::new(),
                    },
                    hand: vec![GameObjectView {
                        object_id: GameObjectId::from_raw(index as u64 * 10 + 1),
                        name: format!("Seat {index} Secret"),
                        zone: ZoneKind::Hand,
                        owner: seat,
                        controller: seat,
                        tapped: false,
                        face_down: false,
                        is_commander: false,
                        mana_cost: None,
                        type_line: "Creature".to_owned(),
                        power: Some(2),
                        toughness: Some(2),
                        counters: Default::default(),
                        attached_to: None,
                        attachments: Vec::new(),
                        buffs: Vec::new(),
                        command_tax: 0,
                    }]
                    .into(),
                    library: vec![GameObjectView {
                        object_id: GameObjectId::from_raw(index as u64 * 10 + 2),
                        name: format!("Seat {index} Top"),
                        zone: ZoneKind::Library,
                        owner: seat,
                        controller: seat,
                        tapped: false,
                        face_down: false,
                        is_commander: false,
                        mana_cost: None,
                        type_line: "Land".to_owned(),
                        power: None,
                        toughness: None,
                        counters: Default::default(),
                        attached_to: None,
                        attachments: Vec::new(),
                        buffs: Vec::new(),
                        command_tax: 0,
                    }]
                    .into(),
                }
            })
            .collect(),
        battlefield: Vec::new(),
        stack: Vec::new(),
        combat: None,
    }
}

fn temp_db_path(label: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("agent-knights-web-{label}-{}-{nanos}.sqlite", std::process::id()))
}

fn cleanup_db(path: &Path) {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut os = path.as_os_str().to_owned();
        os.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(os));
    }
}

struct WebEnv {
    simulator: Simulator,
    web: AgentKnightsWeb,
}

async fn web_env_with_auth_config(steps: Vec<FakeEngineStep>, auth: AdminAuth, web_config: WebConfig) -> WebEnv {
    let driver = Arc::new(FakeEngineDriver::new(steps));
    let simulator = Simulator::with_engine_driver(config(StoreConfig::Memory), driver)
        .await
        .expect("simulator");
    let web = AgentKnightsWeb::with_config(
        simulator.game_service().clone(),
        simulator.thought_service().clone(),
        auth,
        web_config,
    );
    WebEnv { simulator, web }
}

async fn web_env(steps: Vec<FakeEngineStep>) -> WebEnv {
    web_env_with_auth_config(steps, AdminAuth::unconfigured(), WebConfig::default()).await
}

async fn web_env_with_config(steps: Vec<FakeEngineStep>, web_config: WebConfig) -> WebEnv {
    web_env_with_auth_config(steps, AdminAuth::unconfigured(), web_config).await
}

async fn web_env_with_admin(steps: Vec<FakeEngineStep>, username: &str, password: &str) -> WebEnv {
    web_env_with_auth_config(
        steps,
        AdminAuth::from_plain_password(username, password),
        WebConfig::default(),
    )
    .await
}

fn post_json(uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap()
}

fn with_cookie(mut request: Request<Body>, cookie: &str) -> Request<Body> {
    request
        .headers_mut()
        .insert(header::COOKIE, header::HeaderValue::from_str(cookie).unwrap());
    request
}

fn with_peer(mut request: Request<Body>, peer: SocketAddr) -> Request<Body> {
    request.extensions_mut().insert(ConnectInfo(peer));
    request
}

fn with_header(mut request: Request<Body>, name: &str, value: &str) -> Request<Body> {
    request.headers_mut().insert(
        header::HeaderName::from_bytes(name.as_bytes()).unwrap(),
        header::HeaderValue::from_str(value).unwrap(),
    );
    request
}

fn cookie_value(response: &Response, name: &str) -> String {
    for value in response.headers().get_all(header::SET_COOKIE) {
        let raw = value.to_str().unwrap();
        if let Some(rest) = raw.strip_prefix(&format!("{name}=")) {
            return rest.split(';').next().unwrap().to_owned();
        }
    }
    panic!("missing Set-Cookie {name}");
}

async fn wait_for_pending(seat: &SeatHandle) -> PendingGameAction {
    let mut stream = seat.subscribe_updates(None).unwrap();
    loop {
        let batch = stream.next().await.expect("update stream closed");
        for event in batch.events {
            if let UpdateEvent::GameActionPending(action) = event {
                return action.as_ref().clone();
            }
        }
    }
}

async fn next_sse_update(stream: &mut axum::body::BodyDataStream) -> Value {
    let deadline = Instant::now() + StdDuration::from_secs(3);
    loop {
        assert!(Instant::now() < deadline, "sse update timed out");
        let chunk = tokio::time::timeout(StdDuration::from_secs(2), stream.next())
            .await
            .expect("sse chunk timed out")
            .expect("sse stream ended")
            .expect("sse chunk error");
        let text = String::from_utf8_lossy(&chunk);
        if let Some(data) = text.lines().find_map(|line| line.strip_prefix("data:")) {
            return serde_json::from_str(data.trim()).expect("sse update JSON");
        }
    }
}

async fn send(web: &AgentKnightsWeb, request: Request<Body>) -> Response {
    web.router().oneshot(request).await.expect("request failed")
}

fn request(method: &str, uri: &str, token: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    builder.body(Body::empty()).expect("request")
}

fn get(uri: &str, token: Option<&str>) -> Request<Body> { request("GET", uri, token) }

fn post(uri: &str, token: Option<&str>) -> Request<Body> { request("POST", uri, token) }

async fn json_body(response: Response) -> Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read body");
    serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("invalid JSON ({error}): {}", String::from_utf8_lossy(&bytes)))
}

async fn get_json(web: &AgentKnightsWeb, request: Request<Body>) -> (StatusCode, Value) {
    let response = send(web, request).await;
    let status = response.status();
    (status, json_body(response).await)
}

async fn login_cookie(web: &AgentKnightsWeb, username: &str, password: &str) -> String {
    let response = send(
        web,
        post_json("/api/auth/login", json!({"username": username, "password": password})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    format!("ak_admin_session={}", cookie_value(&response, "ak_admin_session"))
}

#[tokio::test]
async fn static_assets_health_and_cors() {
    let env = web_env(Vec::new()).await;

    let dist_built = Path::new(env!("CARGO_MANIFEST_DIR")).join("client/dist/index.html").exists();
    if dist_built {
        for path in ["/", "/index.html", "/games/example"] {
            let response = send(&env.web, get(path, None)).await;
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            let actual = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            assert!(actual.starts_with("text/html"), "{path}: {actual}");
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert!(String::from_utf8_lossy(&bytes).contains("<div id=\"root\"></div>"), "{path}");
        }
        let response = send(&env.web, get("/assets/missing.js", None)).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    } else {
        let response = send(&env.web, get("/", None)).await;
        assert_eq!(
            response.status(),
            StatusCode::NOT_FOUND,
            "client/dist is not built in this checkout"
        );
    }
    let response = send(&env.web, get("/api/not-a-route", None)).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = send(&env.web, get("/api/health", None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await, json!({"ok": true}));

    let cors_request = || {
        Request::builder()
            .method("GET")
            .uri("/api/health")
            .header(header::ORIGIN, "http://example.com")
            .body(Body::empty())
            .unwrap()
    };
    let response = send(&env.web, cors_request()).await;
    assert!(
        response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none(),
        "default config is same-origin only"
    );

    let any_origin = web_env_with_config(Vec::new(), WebConfig::default().with_allowed_origins(AllowedOrigins::Any)).await;
    let response = send(&any_origin.web, cors_request()).await;
    assert_eq!(
        response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|value| value.to_str().ok()),
        Some("*")
    );

    let listed = web_env_with_config(
        Vec::new(),
        WebConfig::default().with_allowed_origins(AllowedOrigins::List(vec!["http://example.com".to_owned()])),
    )
    .await;
    let response = send(&listed.web, cors_request()).await;
    assert_eq!(
        response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|value| value.to_str().ok()),
        Some("http://example.com")
    );
}

#[tokio::test]
async fn role_matrix_filters_state_history_messages_actions_and_thoughts() {
    let env = web_env(vec![
        FakeEngineStep::Events {
            events: vec![
                raw_event("Cast", SeatId::from_index(0), "Cast: Sol Ring"),
                raw_event("Draw", SeatId::from_index(0), "Draw: Seat 0 Top"),
            ],
        },
        FakeEngineStep::Decision {
            action: boolean_action(SeatId::from_index(0)),
            snapshot: Some(snapshot_with_hands(2)),
        },
    ])
    .await;
    let created = env.simulator.game_service().create_game(setup()).await.unwrap();
    let game_id = created.metadata.game_id.to_string();
    let seat0 = created.seat_tokens[0].as_str();
    let seat1 = created.seat_tokens[1].as_str();
    let spectator = created.spectator_token.as_str();
    let admin = created.admin_token.as_str();

    let seat0_handle = created.game.seat(&created.seat_tokens[0]).unwrap();
    wait_for_pending(&seat0_handle).await;
    env.simulator
        .thought_service()
        .journal(&created.seat_tokens[0])
        .unwrap()
        .record("secret plan".to_owned())
        .await
        .unwrap();
    seat0_handle.send_message("hello table".to_owned()).await.unwrap();

    for (token, expected) in [
        (None, json!({"role": "public", "seat": null})),
        (Some(seat0), json!({"role": "seat", "seat": 0})),
        (Some(seat1), json!({"role": "seat", "seat": 1})),
        (Some(spectator), json!({"role": "spectator", "seat": null})),
        (Some(admin), json!({"role": "admin", "seat": null})),
    ] {
        let (status, body) = get_json(&env.web, get(&format!("/api/games/{game_id}/viewer"), token)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, expected);
    }

    let (status, public_state) = get_json(&env.web, get(&format!("/api/games/{game_id}/state"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(public_state["view"], "public");
    assert!(!public_state.to_string().contains("Seat 0 Secret"));
    assert!(!public_state.to_string().contains("Seat 0 Top"));

    let (status, seat_state) = get_json(&env.web, get(&format!("/api/games/{game_id}/state"), Some(seat0))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(seat_state["view"], "seat");
    assert_eq!(seat_state["state"]["seat"], 0);
    assert_eq!(seat_state["state"]["hand"][0]["name"], "Seat 0 Secret");
    assert!(!seat_state.to_string().contains("Seat 1 Secret"));

    for token in [spectator, admin] {
        let (status, full_state) = get_json(&env.web, get(&format!("/api/games/{game_id}/state"), Some(token))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(full_state["view"], "full");
        assert_eq!(full_state["state"]["hidden"].as_array().unwrap().len(), 2);
        assert_eq!(full_state["state"]["seed"], 7);
        assert!(full_state.to_string().contains("Seat 0 Secret"));
        assert!(full_state.to_string().contains("Seat 1 Top"));
    }

    let (status, public_history) = get_json(&env.web, get(&format!("/api/games/{game_id}/history"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        public_history["total"], 1,
        "only public cast events belong to the public view"
    );
    assert_eq!(public_history["events"][0]["payload"]["summary"], "Cast: Sol Ring");

    let (status, seat0_history) = get_json(&env.web, get(&format!("/api/games/{game_id}/history"), Some(seat0))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(seat0_history["total"], 3, "seat sees its draw and thought");
    assert!(seat0_history.to_string().contains("Draw: Seat 0 Top"));
    assert!(seat0_history.to_string().contains("secret plan"));

    let (status, seat1_history) = get_json(&env.web, get(&format!("/api/games/{game_id}/history"), Some(seat1))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(seat1_history["total"], 1);

    for token in [spectator, admin] {
        let (status, history) = get_json(&env.web, get(&format!("/api/games/{game_id}/history"), Some(token))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(history["total"], 3);
    }

    let (status, messages) = get_json(&env.web, get(&format!("/api/games/{game_id}/messages"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(messages["messages"][0]["text"], "hello table");
    assert_eq!(messages["round"]["current_responder"], 1);

    for token in [None, Some(spectator), Some(admin)] {
        let (status, _) = get_json(&env.web, get(&format!("/api/games/{game_id}/actions"), token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{token:?}");
    }
    let (status, actions) = get_json(&env.web, get(&format!("/api/games/{game_id}/actions"), Some(seat0))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(actions["state"], "pending");
    let (status, actions) = get_json(&env.web, get(&format!("/api/games/{game_id}/actions"), Some(seat1))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(actions["state"], "message_pending");

    let (status, _) = get_json(&env.web, get("/api/thoughts", None)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = get_json(&env.web, get("/api/thoughts", Some(spectator))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, thoughts) = get_json(&env.web, get("/api/thoughts", Some(seat0))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(thoughts["thoughts"][0]["text"], "secret plan");
    let (status, thoughts) = get_json(&env.web, get("/api/thoughts", Some(seat1))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(thoughts["thoughts"].as_array().unwrap().len(), 0);

    let (status, _) = get_json(&env.web, get(&format!("/api/games/{game_id}/state"), Some("not-a-token"))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let other = web_env(Vec::new()).await;
    let other_created = other.simulator.game_service().create_game(setup()).await.unwrap();
    let foreign_seat = other_created.seat_tokens[0].as_str();
    let (status, _) = get_json(&env.web, get(&format!("/api/games/{game_id}/state"), Some(foreign_seat))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = get_json(&env.web, get(&format!("/api/games/{game_id}/history"), Some(foreign_seat))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn pagination_covers_game_list_history_and_messages() {
    let env = web_env(vec![
        FakeEngineStep::Events {
            events: vec![
                raw_event("Cast", SeatId::from_index(0), "Cast: Sol Ring"),
                raw_event("Cast", SeatId::from_index(1), "Cast: Arcane Signet"),
            ],
        },
        FakeEngineStep::Decision {
            action: boolean_action(SeatId::from_index(0)),
            snapshot: Some(snapshot_with_hands(2)),
        },
    ])
    .await;

    let mut created_games = Vec::new();
    for _ in 0..3 {
        created_games.push(env.simulator.game_service().create_game(setup()).await.unwrap());
    }

    let (status, page) = get_json(&env.web, get("/api/games?limit=1", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["total"], 3);
    assert_eq!(page["games"].as_array().unwrap().len(), 1);
    assert_eq!(page["next_offset"], 1);

    let (status, _) = get_json(&env.web, get("/api/games?limit=0", None)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "pagination policy rejects zero limit");

    let (status, page) = get_json(&env.web, get("/api/games?offset=2&limit=1", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["games"].as_array().unwrap().len(), 1);
    assert_eq!(page["next_offset"], Value::Null);

    let game = &created_games[0];
    let game_id = game.metadata.game_id.to_string();
    let seat0_handle = game.game.seat(&game.seat_tokens[0]).unwrap();
    wait_for_pending(&seat0_handle).await;
    seat0_handle.send_message("first".to_owned()).await.unwrap();
    game.game
        .seat(&game.seat_tokens[1])
        .unwrap()
        .pass_message_priority()
        .await
        .unwrap();

    let (status, history) = get_json(&env.web, get(&format!("/api/games/{game_id}/history?limit=1"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(history["events"].as_array().unwrap().len(), 1);
    assert_eq!(history["next_offset"], 1);

    let (status, history) = get_json(&env.web, get(&format!("/api/games/{game_id}/history?offset=1&limit=1"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(history["events"].as_array().unwrap().len(), 1);
    assert_eq!(history["next_offset"], Value::Null);

    let (status, messages) = get_json(
        &env.web,
        get(
            &format!("/api/games/{game_id}/messages?limit=1"),
            Some(game.seat_tokens[0].as_str()),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(messages["messages"].as_array().unwrap().len(), 1);
    assert_eq!(messages["messages"][0]["text"], "first");
}

#[tokio::test]
async fn admin_controls_require_admin_and_apply() {
    let env = web_env(vec![FakeEngineStep::Decision {
        action: boolean_action(SeatId::from_index(0)),
        snapshot: Some(snapshot_with_hands(2)),
    }])
    .await;
    let created = env.simulator.game_service().create_game(setup()).await.unwrap();
    let game_id = created.metadata.game_id.to_string();
    let seat0_token = created.seat_tokens[0].as_str();
    let spectator = created.spectator_token.as_str();
    let admin = created.admin_token.as_str();
    let seat0_handle = created.game.seat(&created.seat_tokens[0]).unwrap();
    wait_for_pending(&seat0_handle).await;

    let other = env.simulator.game_service().create_game(setup()).await.unwrap();
    let other_admin = other.admin_token.as_str();

    let end_uri = format!("/api/games/{game_id}/admin/end");
    let clear_uri = format!("/api/games/{game_id}/admin/clear-message-round");

    for uri in [&end_uri, &clear_uri] {
        for (token, expected) in [
            (None, StatusCode::UNAUTHORIZED),
            (Some("not-a-token"), StatusCode::UNAUTHORIZED),
            (Some(seat0_token), StatusCode::FORBIDDEN),
            (Some(spectator), StatusCode::FORBIDDEN),
            (Some(other_admin), StatusCode::FORBIDDEN),
        ] {
            let (status, _) = get_json(&env.web, post(uri, token)).await;
            assert_eq!(status, expected, "{uri} {token:?}");
        }
    }

    let (status, body) = get_json(&env.web, post(&clear_uri, Some(admin))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);
    assert_eq!(body["cleared_round_id"], Value::Null);

    seat0_handle.send_message("hello table".to_owned()).await.unwrap();
    let (status, body) = get_json(&env.web, post(&clear_uri, Some(admin))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["cleared_round_id"].is_string());
    let (status, messages) = get_json(&env.web, get(&format!("/api/games/{game_id}/messages"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(messages["round"], Value::Null);

    let (status, body) = get_json(&env.web, post(&end_uri, Some(admin))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);

    let (status, metadata) = get_json(&env.web, get(&format!("/api/games/{game_id}"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(metadata["status"], "aborted");
    assert_eq!(metadata["error"], "ended by admin");

    let (status, _) = get_json(&env.web, post(&end_uri, Some(admin))).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn events_stream_update_and_reject_bad_tokens() {
    let env = web_env(vec![FakeEngineStep::Decision {
        action: boolean_action(SeatId::from_index(0)),
        snapshot: Some(snapshot_with_hands(2)),
    }])
    .await;
    let created = env.simulator.game_service().create_game(setup()).await.unwrap();
    let game_id = created.metadata.game_id.to_string();
    let seat = created.game.seat(&created.seat_tokens[0]).unwrap();
    wait_for_pending(&seat).await;

    let events_uri = format!("/api/games/{game_id}/events");
    let (status, _) = get_json(&env.web, get(&events_uri, Some("not-a-token"))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let response = send(&env.web, get(&events_uri, Some(created.spectator_token.as_str()))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    assert!(content_type.starts_with("text/event-stream"), "{content_type}");

    let mut stream = response.into_body().into_data_stream();
    let first = tokio::time::timeout(StdDuration::from_secs(2), stream.next())
        .await
        .expect("sse chunk timed out")
        .expect("sse stream ended")
        .expect("sse chunk error");
    let first_text = String::from_utf8_lossy(&first);
    assert!(first_text.contains("event: update"), "{first_text}");
    assert!(first_text.contains("\"metadata\""), "{first_text}");
    assert!(first_text.contains("\"state\""), "{first_text}");
    assert!(first_text.contains("\"messages\""), "{first_text}");

    // Unchanged state emits a cheap keepalive comment, not a full update payload.
    let keepalive = tokio::time::timeout(StdDuration::from_secs(2), stream.next())
        .await
        .expect("sse keepalive timed out")
        .expect("sse stream ended")
        .expect("sse keepalive chunk error");
    let keepalive_text = String::from_utf8_lossy(&keepalive);
    assert!(keepalive_text.contains("keepalive"), "{keepalive_text}");
    assert!(!keepalive_text.contains("event: update"), "{keepalive_text}");

    // A real change produces a fresh update event.
    seat.send_message("sse change".to_owned()).await.unwrap();
    let deadline = Instant::now() + StdDuration::from_secs(3);
    let update_text = loop {
        assert!(Instant::now() < deadline, "sse update after message timed out");
        let chunk = tokio::time::timeout(StdDuration::from_secs(2), stream.next())
            .await
            .expect("sse update timed out")
            .expect("sse stream ended")
            .expect("sse update chunk error");
        let text = String::from_utf8_lossy(&chunk).into_owned();
        if text.contains("event: update") {
            break text;
        }
    };
    assert!(update_text.contains("sse change"), "{update_text}");
}

#[tokio::test]
async fn messages_endpoint_and_sse_stream_serve_the_newest_page_after_two_hundred_messages() {
    let env = web_env(vec![FakeEngineStep::Decision {
        action: boolean_action(SeatId::from_index(0)),
        snapshot: Some(snapshot_with_hands(2)),
    }])
    .await;
    let mut setup = setup();
    setup.seats[1].silent = true;
    let created = env.simulator.game_service().create_game(setup).await.unwrap();
    let game_id = created.metadata.game_id.to_string();
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    wait_for_pending(&seat0).await;

    for index in 1..=201 {
        seat0.send_message(format!("message {index}")).await.unwrap();
    }

    let (status, page) = get_json(
        &env.web,
        get(&format!("/api/games/{game_id}/messages?latest=true&limit=200"), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let page_messages = page["messages"].as_array().unwrap();
    assert_eq!(page_messages.len(), 200);
    assert_eq!(page_messages[0]["message_id"], 2);
    assert_eq!(page_messages[199]["message_id"], 201);
    assert_eq!(page_messages[199]["text"], "message 201");

    let (status, oldest) = get_json(&env.web, get(&format!("/api/games/{game_id}/messages?limit=200"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(oldest["messages"][0]["message_id"], 1);
    assert_eq!(oldest["messages"].as_array().unwrap().len(), 200);

    let (status, _) = get_json(
        &env.web,
        get(&format!("/api/games/{game_id}/messages?after=10&latest=true"), None),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let response = send(
        &env.web,
        get(
            &format!("/api/games/{game_id}/events"),
            Some(created.spectator_token.as_str()),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut stream = response.into_body().into_data_stream();
    let first = next_sse_update(&mut stream).await;
    let first_messages = first["messages"]["messages"].as_array().unwrap();
    assert_eq!(first_messages.len(), 200);
    assert_eq!(first_messages[0]["message_id"], 2);
    assert_eq!(first_messages[199]["message_id"], 201);
    assert_eq!(first_messages[199]["text"], "message 201");
    assert_eq!(first["messages"]["round"], Value::Null);

    seat0.send_message("message 202".to_owned()).await.unwrap();
    let next = next_sse_update(&mut stream).await;
    let next_messages = next["messages"]["messages"].as_array().unwrap();
    assert_eq!(next_messages.len(), 200);
    assert_eq!(next_messages[0]["message_id"], 3);
    assert_eq!(next_messages[199]["message_id"], 202);
    assert_eq!(next_messages[199]["text"], "message 202");
}

#[tokio::test]
async fn admin_resume_persisted_game_reports_progress_and_tokens() {
    let path = temp_db_path("resume");
    let driver = Arc::new(FakeEngineDriver::new(vec![FakeEngineStep::Decision {
        action: boolean_action(SeatId::from_index(0)),
        snapshot: Some(snapshot_with_hands(2)),
    }]));

    let first = Simulator::with_engine_driver(config(StoreConfig::Sqlite(path.clone())), driver.clone())
        .await
        .unwrap();
    let created = first.game_service().create_game(setup()).await.unwrap();
    let game_id = created.metadata.game_id.to_string();
    let admin_token = created.admin_token.as_str().to_owned();
    let old_seat_token = created.seat_tokens[0].as_str().to_owned();
    wait_for_pending(&created.game.seat(&created.seat_tokens[0]).unwrap()).await;
    first.shutdown();
    drop(first);

    let second = Simulator::with_engine_driver(config(StoreConfig::Sqlite(path.clone())), driver)
        .await
        .unwrap();
    let web = AgentKnightsWeb::new(second.game_service().clone(), second.thought_service().clone());

    let (status, listed) = get_json(&web, get("/api/games", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed["total"], 1);
    assert_eq!(listed["games"][0]["game_id"], game_id);

    let (status, metadata) = get_json(&web, get(&format!("/api/games/{game_id}"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(metadata["status"], "running");

    let (status, _) = get_json(&web, get(&format!("/api/games/{game_id}/state"), Some(&old_seat_token))).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "persisted game is not live before resume");

    let resume_uri = format!("/api/games/{game_id}/resume");
    let (status, _) = get_json(&web, get(&resume_uri, None)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = get_json(&web, get(&resume_uri, Some(&old_seat_token))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = get_json(&web, post(&resume_uri, None)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = get_json(&web, get(&resume_uri, Some(&admin_token))).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no resume job has started yet");

    let (status, body) = get_json(&web, post(&resume_uri, Some(&admin_token))).await;
    assert_eq!(status, StatusCode::OK);
    let state_ok = match body["state"].as_str() {
        Some("resuming" | "ready") => true,
        Some(_) | None => false,
    };
    assert!(state_ok, "{body}");

    let deadline = Instant::now() + StdDuration::from_secs(5);
    let ready = loop {
        let (status, status_body) = get_json(&web, get(&resume_uri, Some(&admin_token))).await;
        assert_eq!(status, StatusCode::OK);
        if status_body["state"] == "ready" {
            break status_body;
        }
        assert_ne!(status_body["state"], "failed", "{status_body}");
        assert!(Instant::now() < deadline, "resume timed out: {status_body}");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    };
    assert_eq!(ready["progress_percent"], 100);
    assert_eq!(ready["metadata"]["game_id"], game_id);
    assert_eq!(ready["seat_tokens"].as_array().unwrap().len(), 2);
    assert!(ready["spectator_token"].is_string());
    assert!(ready["admin_token"].is_string());

    let resumed_seat = ready["seat_tokens"][0].as_str().unwrap();
    let (status, state) = get_json(&web, get(&format!("/api/games/{game_id}/state"), Some(resumed_seat))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["view"], "seat");
    assert_eq!(state["state"]["hand"][0]["name"], "Seat 0 Secret");

    second.shutdown();
    drop(second);
    cleanup_db(&path);
}

#[tokio::test]
async fn watch_session_admin_login_creation_and_handoff() {
    let env = web_env_with_admin(
        vec![FakeEngineStep::Decision {
            action: boolean_action(SeatId::from_index(0)),
            snapshot: Some(snapshot_with_hands(2)),
        }],
        "admin",
        "secret",
    )
    .await;
    let created = env.simulator.game_service().create_game(setup()).await.unwrap();
    let game_id = created.metadata.game_id.to_string();
    wait_for_pending(&created.game.seat(&created.seat_tokens[0]).unwrap()).await;

    // Anonymous watch sets an HttpOnly spectator cookie and unlocks the omniscient view.
    let response = send(&env.web, post(&format!("/api/games/{game_id}/watch"), None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .any(|value| value.to_str().unwrap().contains("HttpOnly"))
    );
    let watch_cookie = format!("ak_token={}", cookie_value(&response, "ak_token"));
    let (status, state) = get_json(
        &env.web,
        with_cookie(get(&format!("/api/games/{game_id}/state"), None), &watch_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["view"], "full");
    assert!(state.to_string().contains("Seat 0 Secret"));
    let (status, viewer) = get_json(
        &env.web,
        with_cookie(get(&format!("/api/games/{game_id}/viewer"), None), &watch_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(viewer["role"], "spectator");

    // Auth me/login/logout.
    let (status, me) = get_json(&env.web, get("/api/auth/me", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me, json!({"admin": false, "username": null}));

    let (status, _) = get_json(
        &env.web,
        post_json("/api/auth/login", json!({"username": "admin", "password": "wrong"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let response = send(
        &env.web,
        post_json("/api/auth/login", json!({"username": "admin", "password": "secret"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let login_cookie = format!("ak_admin_session={}", cookie_value(&response, "ak_admin_session"));
    assert_eq!(json_body(response).await, json!({"admin": true, "username": "admin"}));

    let (status, me) = get_json(&env.web, with_cookie(get("/api/auth/me", None), &login_cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me, json!({"admin": true, "username": "admin"}));

    // Admin session reads the full view and gates mutations on X-AK-Admin.
    let (status, admin_state) = get_json(
        &env.web,
        with_cookie(get(&format!("/api/games/{game_id}/state"), None), &login_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(admin_state["view"], "full");

    let handoff_uri = format!("/api/games/{game_id}/admin/handoff");
    let (status, handoff) = get_json(&env.web, with_cookie(get(&handoff_uri, None), &login_cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(handoff["seat_tokens"].as_array().unwrap().len(), 2);

    let resume_uri = format!("/api/games/{game_id}/resume");
    let (status, resume) = get_json(&env.web, with_cookie(get(&resume_uri, None), &login_cookie)).await;
    assert_eq!(status, StatusCode::OK, "admin session GETs do not need the CSRF header");
    assert_eq!(resume["state"], "ready");

    let clear_uri = format!("/api/games/{game_id}/admin/clear-message-round");
    let (status, _) = get_json(&env.web, with_cookie(post(&clear_uri, None), &login_cookie)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "session mutations require X-AK-Admin");
    let (status, cleared) = get_json(
        &env.web,
        with_header(with_cookie(post(&clear_uri, None), &login_cookie), "x-ak-admin", "1"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cleared["ok"], true);

    // Create game through the admin session; core spectator/admin tokens are never returned.
    let create_request = with_header(
        with_cookie(
            post_json(
                "/api/games",
                json!({
                    "decks": [DECK, DECK],
                    "player_names": ["One", "Two"],
                    "table_talk": "off",
                    "max_turns": 5
                }),
            ),
            &login_cookie,
        ),
        "x-ak-admin",
        "1",
    );
    let response = send(&env.web, create_request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let started_body = json_body(response).await;
    let new_game_id = started_body["game_id"].as_str().unwrap().to_owned();
    assert_eq!(started_body["state"], "creating");
    let creation_uri = format!("/api/games/{new_game_id}/creation");
    let deadline = Instant::now() + StdDuration::from_secs(5);
    let created_body = loop {
        let (status, body) = get_json(&env.web, with_cookie(get(&creation_uri, None), &login_cookie)).await;
        assert_eq!(status, StatusCode::OK);
        match body["state"].as_str().unwrap_or("") {
            "ready" => break body,
            "failed" => panic!("create failed: {body}"),
            "creating" => {}
            other => panic!("unexpected create state {other}: {body}"),
        }
        assert!(Instant::now() < deadline, "create timed out: {body}");
        tokio::time::sleep(StdDuration::from_millis(10)).await;
    };
    assert_eq!(created_body["seat_tokens"].as_array().unwrap().len(), 2);
    assert!(created_body.get("spectator_token").is_none());
    assert!(created_body.get("admin_token").is_none());
    let (status, detail) = get_json(&env.web, get(&format!("/api/games/{new_game_id}"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["live"], true);
    assert_eq!(detail["seat_lives"].as_array().unwrap().len(), 2);
    let (status, listed) = get_json(&env.web, get("/api/games", None)).await;
    assert_eq!(status, StatusCode::OK);
    let listed_entry = listed["games"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["game_id"] == new_game_id)
        .expect("created game in list");
    assert_eq!(listed_entry["live"], true);
    assert_eq!(listed_entry["seat_lives"].as_array().unwrap().len(), 2);

    // Logout destroys the session server-side and clears the cookie.
    let response = send(&env.web, with_cookie(post("/api/auth/logout", None), &login_cookie)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .any(|value| value.to_str().unwrap().starts_with("ak_admin_session=;"))
    );
    let (status, me) = get_json(&env.web, with_cookie(get("/api/auth/me", None), &login_cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["admin"], false);
}

#[tokio::test]
async fn large_game_setup_stays_responsive_and_lists_creating_games() {
    let fixture = std::fs::read_to_string(fixture_path()).unwrap();
    let fixture_body = fixture.trim().trim_start_matches('[').trim_end_matches(']').trim();
    let mut cards = String::from("[");
    cards.push_str(fixture_body);
    for index in 0..80_000u32 {
        cards.push_str(&format!(
            ",{{\"name\":\"Dummy {index}\",\"legalities\":{{\"commander\":\"not_legal\"}}}}"
        ));
    }
    cards.push(']');
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let cards_path = std::env::temp_dir().join(format!("agent-knights-web-large-{}-{nanos}.json", std::process::id()));
    std::fs::write(&cards_path, cards).unwrap();

    let driver = Arc::new(FakeEngineDriver::new(Vec::new()));
    let simulator = Simulator::with_engine_driver(
        SimulatorConfig::new(cards_path.clone())
            .with_token_config(TokenConfig::new(
                "agent-knights",
                SIGNING_SECRET.to_vec(),
                Duration::seconds(3600),
            ))
            .with_store(StoreConfig::Memory)
            .with_default_max_turns(5)
            .with_default_message_timeout(Duration::seconds(30)),
        driver,
    )
    .await
    .unwrap();
    let web = AgentKnightsWeb::new(simulator.game_service().clone(), simulator.thought_service().clone());
    let started_at = Instant::now();
    let started = simulator.game_service().start_create_game(setup()).await.unwrap();
    tokio::time::sleep(StdDuration::from_millis(20)).await;
    let (status, health) = get_json(&web, get("/api/health", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(health, json!({"ok": true}));
    let elapsed = started_at.elapsed();
    assert!(
        elapsed < StdDuration::from_millis(400),
        "health waited on blocking game setup: {elapsed:?}"
    );

    let game_id = started.game_id.to_string();
    let (status, listed) = get_json(&web, get("/api/games", None)).await;
    assert_eq!(status, StatusCode::OK);
    let creating_entry = listed["creating"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["game_id"] == game_id)
        .expect("in-progress creation listed");
    assert_eq!(creating_entry["state"], "creating");
    assert!(creating_entry["progress_percent"].is_u64(), "{creating_entry}");

    let (status, later_page) = get_json(&web, get("/api/games?offset=1&limit=1", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        later_page["creating"].as_array().unwrap().is_empty(),
        "creating is first-page only: {later_page}"
    );

    let deadline = Instant::now() + StdDuration::from_secs(15);
    loop {
        let creation = simulator.game_service().create_status(started.game_id).await.unwrap();
        match creation.state {
            agent_knights_game::CreateState::Ready => break,
            agent_knights_game::CreateState::Failed => panic!("create failed: {:?}", creation.message),
            agent_knights_game::CreateState::Creating => {}
        }
        assert!(Instant::now() < deadline, "large create job timed out");
        tokio::time::sleep(StdDuration::from_millis(20)).await;
    }

    let (status, listed) = get_json(&web, get("/api/games", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        listed["creating"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["game_id"] != game_id),
        "ready creation is no longer listed as creating: {listed}"
    );
    assert!(
        listed["games"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["game_id"] == game_id),
        "created game is listed once ready: {listed}"
    );
    let _ = std::fs::remove_file(cards_path);
}

#[tokio::test]
async fn finished_game_export_setup_history_and_list_classification() {
    let mut loss = raw_event("LifeLoss", SeatId::from_index(1), "LifeLoss");
    loss.amount = Some(2);
    loss.life = Some(0);
    let mut final_snapshot = snapshot_with_hands(2);
    final_snapshot.players[1].public.eliminated = true;
    final_snapshot.players[1].public.life = 0;
    let env = web_env(vec![
        FakeEngineStep::Decision {
            action: boolean_action(SeatId::from_index(0)),
            snapshot: Some(snapshot_with_hands(2)),
        },
        FakeEngineStep::Events { events: vec![loss] },
        FakeEngineStep::Finish {
            outcome: EngineOutcome::Finished {
                outcome: GameOutcome::Winner {
                    seat: SeatId::from_index(0),
                    reason: "test victory".to_owned(),
                },
            },
            snapshot: Some(final_snapshot),
            events: Vec::new(),
        },
    ])
    .await;
    let created = env.simulator.game_service().create_game(setup()).await.unwrap();
    let game_id = created.metadata.game_id.to_string();
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    let pending = wait_for_pending(&seat0).await;
    seat0
        .submit_game_action(pending.action_id, GameActionPayload::Boolean(true))
        .await
        .unwrap();
    let deadline = Instant::now() + StdDuration::from_secs(5);
    loop {
        if env
            .simulator
            .game_service()
            .game_metadata(created.metadata.game_id)
            .await
            .unwrap()
            .status()
            == GameStatus::Finished
        {
            break;
        }
        assert!(Instant::now() < deadline, "game did not finish");
        tokio::time::sleep(StdDuration::from_millis(10)).await;
    }

    let (status, state) = get_json(&env.web, get(&format!("/api/games/{game_id}/state"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["state"]["players"][1]["eliminated"], true);

    let (status, history) = get_json(&env.web, get(&format!("/api/games/{game_id}/history"), None)).await;
    assert_eq!(status, StatusCode::OK);
    let loss_event = history["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["payload"]["kind"] == "LifeLoss")
        .expect("life loss history event");
    assert_eq!(loss_event["payload"]["amount"], 2);
    assert_eq!(loss_event["payload"]["life"], 0);

    let (status, detail) = get_json(&env.web, get(&format!("/api/games/{game_id}"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["live"], false);
    assert_eq!(detail["setup"]["table_talk"], "off");
    assert_eq!(detail["setup"]["message_timeout_ms"], 30_000);
    assert_eq!(detail["setup"]["silent_seats"], json!([]));
    assert_eq!(detail["setup"]["deck_sources"], json!([null, null]));

    let (status, listed) = get_json(&env.web, get("/api/games", None)).await;
    assert_eq!(status, StatusCode::OK);
    let entry = listed["games"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["game_id"] == game_id)
        .expect("finished game in list");
    assert_eq!(entry["status"], "finished");
    assert_eq!(entry["live"], false);

    let export_uri = format!("/api/games/{game_id}/admin/export");
    let (status, _) = get_json(&env.web, get(&export_uri, None)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, archive) = get_json(&env.web, get(&export_uri, Some(created.admin_token.as_str()))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(archive["metadata"]["status"], "finished");
    assert_eq!(archive["setup"]["table_talk"], "off");
    assert_eq!(archive["actions"].as_array().unwrap().len(), 1);
    assert_eq!(archive["actions"][0]["seat"], 0);
    assert_eq!(archive["actions"][0]["payload"]["kind"], "boolean");
    assert_eq!(archive["actions"][0]["payload"]["value"], true);
}

#[tokio::test]
async fn game_detail_sanitizes_file_deck_sources() {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let deck_path = std::env::temp_dir().join(format!("agent-knights-web-deck-{}-{nanos}.txt", std::process::id()));
    std::fs::write(&deck_path, DECK).unwrap();
    let deck_path_text = deck_path.to_string_lossy().into_owned();
    let env = web_env(vec![FakeEngineStep::Decision {
        action: boolean_action(SeatId::from_index(0)),
        snapshot: Some(snapshot_with_hands(2)),
    }])
    .await;
    let mut game_setup = setup();
    game_setup.seats = vec![SeatSetup::new(deck_path_text.clone()), SeatSetup::new(DECK)];
    let created = env.simulator.game_service().create_game(game_setup).await.unwrap();
    let game_id = created.metadata.game_id.to_string();

    let (status, detail) = get_json(&env.web, get(&format!("/api/games/{game_id}"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["setup"]["deck_sources"], json!([null, null]));
    assert!(!detail.to_string().contains(&deck_path_text));

    let (status, archive) = get_json(
        &env.web,
        get(
            &format!("/api/games/{game_id}/admin/export"),
            Some(created.admin_token.as_str()),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(archive["setup"]["deck_sources"], json!([null, null]));
    assert!(!archive.to_string().contains(&deck_path_text));
    let _ = std::fs::remove_file(deck_path);
}

#[tokio::test]
async fn card_lookup_reads_catalog() {
    let env = web_env(Vec::new()).await;
    let response = send(&env.web, get("/api/cards/Isamaru%2C%20Hound%20of%20Konda", None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let card = json_body(response).await;
    assert_eq!(card["name"], "Isamaru, Hound of Konda");
    assert_eq!(card["mana_cost"], "{W}");
    assert_eq!(card["type_line"], "Legendary Creature — Dog");
    assert_eq!(card["power"], "2");

    let response = send(&env.web, get("/api/cards/savannah%20lions", None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["name"], "Savannah Lions");

    let response = send(&env.web, get("/api/cards/Not%20A%20Card", None)).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn login_rate_limit_uses_peer_and_trusted_proxy_chain() {
    let env = web_env_with_admin(Vec::new(), "admin", "secret").await;
    let trusted_peer: SocketAddr = "127.0.0.1:40000".parse().unwrap();
    let client_chain = "198.51.100.1, 203.0.113.7";

    for _ in 0..5 {
        let request = with_peer(
            with_header(
                post_json("/api/auth/login", json!({"username": "admin", "password": "wrong"})),
                "x-forwarded-for",
                client_chain,
            ),
            trusted_peer,
        );
        let (status, _) = get_json(&env.web, request).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    let locked = with_peer(
        with_header(
            post_json("/api/auth/login", json!({"username": "admin", "password": "wrong"})),
            "x-forwarded-for",
            client_chain,
        ),
        trusted_peer,
    );
    let (status, _) = get_json(&env.web, locked).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

    // The proxy-appended rightmost client is the key; another client is independent.
    let other_client = with_peer(
        with_header(
            post_json("/api/auth/login", json!({"username": "admin", "password": "wrong"})),
            "x-forwarded-for",
            "198.51.100.1, 203.0.113.8",
        ),
        trusted_peer,
    );
    let (status, _) = get_json(&env.web, other_client).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // An untrusted direct peer ignores X-Forwarded-For entirely, so header spoofing
    // cannot rotate keys.
    let direct_peer: SocketAddr = "192.0.2.10:50000".parse().unwrap();
    for index in 0..5 {
        let request = with_peer(
            with_header(
                post_json("/api/auth/login", json!({"username": "admin", "password": "wrong"})),
                "x-forwarded-for",
                &format!("10.0.0.{index}"),
            ),
            direct_peer,
        );
        let (status, _) = get_json(&env.web, request).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "attempt {index}");
    }
    let spoofed_direct = with_peer(
        with_header(
            post_json("/api/auth/login", json!({"username": "admin", "password": "wrong"})),
            "x-forwarded-for",
            "10.0.0.99",
        ),
        direct_peer,
    );
    let (status, _) = get_json(&env.web, spoofed_direct).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn create_failure_reports_failed_without_tokens() {
    let env = web_env_with_admin(Vec::new(), "admin", "secret").await;
    let cookie = login_cookie(&env.web, "admin", "secret").await;
    let response = send(
        &env.web,
        with_header(
            with_cookie(post_json("/api/games", json!({"decks": [DECK]})), &cookie),
            "x-ak-admin",
            "1",
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let started = json_body(response).await;
    assert_eq!(started["state"], "creating");
    let new_game_id = started["game_id"].as_str().unwrap().to_owned();
    let creation_uri = format!("/api/games/{new_game_id}/creation");
    let deadline = Instant::now() + StdDuration::from_secs(5);
    let failed = loop {
        let (status, body) = get_json(&env.web, with_cookie(get(&creation_uri, None), &cookie)).await;
        assert_eq!(status, StatusCode::OK);
        match body["state"].as_str().unwrap_or("") {
            "failed" => break body,
            "creating" => {}
            other => panic!("expected create failure, got {other}: {body}"),
        }
        assert!(Instant::now() < deadline, "create failure timed out: {body}");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    };
    assert_eq!(failed["phase"], "failed");
    assert!(failed["message"].is_string(), "{failed}");
    assert!(failed["metadata"].is_null(), "{failed}");
    assert!(failed["seat_tokens"].is_null(), "{failed}");
    assert!(failed["seat_handles"].is_null(), "{failed}");
    assert!(failed.get("spectator_token").is_none(), "{failed}");
    assert!(failed.get("admin_token").is_none(), "{failed}");
}

#[tokio::test]
async fn watch_can_be_gated_and_cookie_flags_are_configurable() {
    let config = WebConfig::default().with_public_watch(false).with_cookies(CookieConfig {
        secure: false,
        same_site: SameSitePolicy::Strict,
    });
    let env = web_env_with_auth_config(Vec::new(), AdminAuth::from_plain_password("admin", "secret"), config).await;
    let created = env.simulator.game_service().create_game(setup()).await.unwrap();
    let game_id = created.metadata.game_id.to_string();
    let watch_uri = format!("/api/games/{game_id}/watch");

    let (status, _) = get_json(&env.web, post(&watch_uri, None)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let cookie = login_cookie(&env.web, "admin", "secret").await;
    let response = send(
        &env.web,
        with_header(with_cookie(post(&watch_uri, None), &cookie), "x-ak-admin", "1"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let set_cookie = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with("ak_token="))
        .expect("watch cookie");
    assert!(set_cookie.contains("HttpOnly"), "{set_cookie}");
    assert!(set_cookie.contains("SameSite=Strict"), "{set_cookie}");
    assert!(!set_cookie.contains("Secure"), "{set_cookie}");
}

#[tokio::test]
async fn default_web_config_is_safe() {
    let config = WebConfig::default();
    assert!(config.cookies.secure);
    assert_eq!(config.cookies.same_site, SameSitePolicy::Lax);
    assert_eq!(config.allowed_origins, AllowedOrigins::SameOrigin);
    assert!(config.public_watch);
    assert!(config.trusted_proxies.contains(&IpAddr::from([127, 0, 0, 1])));
}

#[tokio::test]
async fn admin_settings_endpoint_updates_runtime_and_persisted_setup() {
    let env = web_env(vec![FakeEngineStep::Decision {
        action: boolean_action(SeatId::from_index(0)),
        snapshot: Some(snapshot_with_hands(2)),
    }])
    .await;
    let created = env.simulator.game_service().create_game(setup()).await.unwrap();
    let game_id = created.metadata.game_id.to_string();
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    wait_for_pending(&seat0).await;
    let admin = created.admin_token.as_str();
    let settings_uri = format!("/api/games/{game_id}/admin/settings");
    let other = env.simulator.game_service().create_game(setup()).await.unwrap();
    let other_admin = other.admin_token.as_str();

    for (token, expected) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some("not-a-token"), StatusCode::UNAUTHORIZED),
        (Some(created.seat_tokens[0].as_str()), StatusCode::FORBIDDEN),
        (Some(created.spectator_token.as_str()), StatusCode::FORBIDDEN),
        (Some(other_admin), StatusCode::FORBIDDEN),
    ] {
        let (status, _) = get_json(&env.web, get(&settings_uri, token)).await;
        assert_eq!(status, expected, "GET {settings_uri} {token:?}");

        let mut post_request = post_json(&settings_uri, json!({"tts": {"state": "disabled"}}));
        if let Some(token) = token {
            post_request = with_header(post_request, "authorization", &format!("Bearer {token}"));
        }
        let (status, _) = get_json(&env.web, post_request).await;
        assert_eq!(status, expected, "POST {settings_uri} {token:?}");
    }

    let (status, initial) = get_json(&env.web, get(&settings_uri, Some(admin))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(initial["table_talk"], "off");
    assert_eq!(initial["message_timeout_ms"], 30_000);
    assert_eq!(initial["action_timeout_ms"], 120_000);
    assert_eq!(initial["tts"]["enabled"], true);
    assert_eq!(initial["tts"]["available"], false);
    assert_eq!(initial["tts"]["speed"].as_f64(), Some(1.6));
    assert!(initial["tts"]["instructions"].is_string());
    assert_eq!(initial["tts"]["default_speed"].as_f64(), Some(1.6));
    assert!(initial["tts"]["default_instructions"].is_string());
    assert_eq!(initial["agents_available"], false);
    assert_eq!(initial["seat_agents"].as_array().unwrap().len(), 2);
    assert!(
        initial["seat_agents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|agent| agent["kind"] == "external")
    );

    let updated = json!({
        "table_talk": "turn_start",
        "message_timeout_ms": 9000,
        "action_timeout_ms": 0,
        "tts": { "state": "enabled", "speed": 1.25, "instructions": "  calm delivery  " },
        "seat_agents": [
            { "kind": "integrated", "startup_prompt": "  play control  " },
            { "kind": "external", "startup_prompt": "ignored" }
        ]
    });
    let (status, body) = get_json(
        &env.web,
        with_header(post_json(&settings_uri, updated), "authorization", &format!("Bearer {admin}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table_talk"], "turn_start");
    assert_eq!(body["message_timeout_ms"], 9000);
    assert_eq!(body["action_timeout_ms"], 0);
    assert_eq!(body["tts"]["enabled"], true);
    assert_eq!(body["tts"]["speed"], 1.25);
    assert_eq!(body["tts"]["instructions"], "calm delivery");
    assert_eq!(body["seat_agents"][0]["kind"], "integrated");
    assert_eq!(body["seat_agents"][0]["startup_prompt"], "play control");
    assert_eq!(body["seat_agents"][1]["kind"], "external");
    assert!(body["seat_agents"][1].get("startup_prompt").is_none());

    let (status, detail) = get_json(&env.web, get(&format!("/api/games/{game_id}"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["setup"]["seat_agents"][0]["kind"], "integrated");
    assert_eq!(detail["setup"]["seat_agents"][0]["startup_prompt"], "play control");
    assert_eq!(detail["setup"]["table_talk"], "turn_start");
    assert_eq!(detail["setup"]["message_timeout_ms"], 9000);
    assert_eq!(detail["setup"]["action_timeout_ms"], 0);
    assert_eq!(detail["setup"]["tts"]["state"], "enabled");
    assert_eq!(detail["setup"]["tts"]["speed"], 1.25);
    assert_eq!(detail["setup"]["tts"]["instructions"], "calm delivery");

    let (status, body) = get_json(
        &env.web,
        with_header(
            post_json(&settings_uri, json!({"tts": {"state": "disabled"}})),
            "authorization",
            &format!("Bearer {admin}"),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["tts"]["enabled"], false);
    let (status, detail) = get_json(&env.web, get(&format!("/api/games/{game_id}"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["setup"]["tts"], json!({"state": "disabled"}));

    let (status, _) = get_json(
        &env.web,
        with_header(
            post_json(&settings_uri, json!({"tts": {"state": "enabled", "speed": 9.0}})),
            "authorization",
            &format!("Bearer {admin}"),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = get_json(
        &env.web,
        with_header(
            post_json(&settings_uri, json!({"message_timeout_ms": 0})),
            "authorization",
            &format!("Bearer {admin}"),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = get_json(
        &env.web,
        with_header(
            post_json(&settings_uri, json!({"seat_agents": [{"kind": "integrated"}]})),
            "authorization",
            &format!("Bearer {admin}"),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = get_json(
        &env.web,
        with_header(
            post_json(
                &settings_uri,
                json!({"seat_agents": [
                    {"kind": "integrated", "startup_prompt": "x".repeat(2001)},
                    {"kind": "external"}
                ]}),
            ),
            "authorization",
            &format!("Bearer {admin}"),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = get_json(&env.web, post(&format!("/api/games/{game_id}/admin/end"), Some(admin))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get_json(
        &env.web,
        with_header(
            post_json(&settings_uri, json!({"tts": {"state": "enabled"}})),
            "authorization",
            &format!("Bearer {admin}"),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

struct RecordingTtsAdapter {
    calls: Mutex<Vec<(f32, Option<String>)>>,
}

#[async_trait]
impl TtsAdapter for RecordingTtsAdapter {
    fn name(&self) -> &'static str { "fake" }

    fn content_type(&self) -> &'static str { "audio/mpeg" }

    fn profile_for_slot(&self, slot: usize) -> VoiceProfile {
        VoiceProfile {
            adapter: self.name(),
            voice_id: format!("voice-{slot}"),
            model: None,
        }
    }

    async fn synthesize(&self, request: &TtsRequest<'_>) -> Result<Vec<u8>, TtsError> {
        self.calls
            .lock()
            .unwrap()
            .push((request.speed, request.instructions.map(str::to_owned)));
        Ok(b"fake-audio".to_vec())
    }
}

#[tokio::test]
async fn game_tts_toggle_and_generation_overrides_affect_messages_audio_and_sse() {
    let driver = Arc::new(FakeEngineDriver::new(vec![FakeEngineStep::Decision {
        action: boolean_action(SeatId::from_index(0)),
        snapshot: Some(snapshot_with_hands(2)),
    }]));
    let simulator = Simulator::with_engine_driver(config(StoreConfig::Memory), driver)
        .await
        .unwrap();
    let adapter = Arc::new(RecordingTtsAdapter {
        calls: Mutex::new(Vec::new()),
    });
    let tts = Arc::new(TtsService::new(
        adapter.clone(),
        None,
        None,
        Some("service default".to_owned()),
        1.5,
    ));
    let web = AgentKnightsWeb::new(simulator.game_service().clone(), simulator.thought_service().clone()).with_tts(Some(tts));
    let created = simulator.game_service().create_game(setup()).await.unwrap();
    let game_id = created.metadata.game_id.to_string();
    let admin = created.admin_token.as_str();
    let seat0 = created.game.seat(&created.seat_tokens[0]).unwrap();
    wait_for_pending(&seat0).await;
    let message = seat0.send_message("hello table".to_owned()).await.unwrap();
    let audio_uri = format!("/api/games/{game_id}/messages/{}/audio", message.message_id.raw());

    let (status, page) = get_json(&web, get(&format!("/api/games/{game_id}/messages"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["tts_enabled"], true);

    let response = send(&web, get(&audio_uri, None)).await;
    assert_eq!(response.status(), StatusCode::OK);

    let settings_uri = format!("/api/games/{game_id}/admin/settings");
    let (status, updated) = get_json(
        &web,
        with_header(
            post_json(&settings_uri, json!({"tts": {"state": "disabled"}})),
            "authorization",
            &format!("Bearer {admin}"),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["tts"]["enabled"], false);

    let (status, page) = get_json(&web, get(&format!("/api/games/{game_id}/messages"), None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["tts_enabled"], false);
    let response = send(&web, get(&audio_uri, None)).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = send(
        &web,
        get(
            &format!("/api/games/{game_id}/events"),
            Some(created.spectator_token.as_str()),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut stream = response.into_body().into_data_stream();
    let first = next_sse_update(&mut stream).await;
    assert_eq!(first["messages"]["tts_enabled"], false);

    let (status, updated) = get_json(
        &web,
        with_header(
            post_json(
                &settings_uri,
                json!({
                    "tts": {
                        "state": "enabled",
                        "speed": 2.0,
                        "instructions": "custom delivery"
                    }
                }),
            ),
            "authorization",
            &format!("Bearer {admin}"),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["tts"]["enabled"], true);
    assert_eq!(updated["tts"]["speed"], 2.0);

    let next = next_sse_update(&mut stream).await;
    assert_eq!(next["messages"]["tts_enabled"], true);

    let response = send(&web, get(&audio_uri, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let calls = adapter.calls.lock().unwrap().clone();
    assert_eq!(
        calls,
        vec![
            (1.5, Some("service default".to_owned())),
            (2.0, Some("custom delivery".to_owned())),
        ]
    );
}
