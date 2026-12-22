use std::path::PathBuf;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
    response::Response,
};
use control_tower_web::ControlTowerWeb;
use http_body_util::BodyExt;
use roost_broker::RoostBroker;
use roost_core::RoostConfig;
use roost_store::SqliteStore;
use tower::ServiceExt;

fn app() -> (ControlTowerWeb, RoostBroker) {
    let broker = RoostBroker::new(
        SqliteStore::open_in_memory().unwrap(),
        RoostConfig {
            roles_dir: PathBuf::from("/nonexistent"),
            max_hops: roost_core::DEFAULT_MAX_HOPS,
            token_idle_timeout_secs: roost_core::DEFAULT_TOKEN_IDLE_TIMEOUT_SECS,
        },
    );
    let web = ControlTowerWeb::new(broker.clone());
    (web, broker)
}

async fn body_text(response: Response) -> String {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

async fn request(web: &ControlTowerWeb, request: Request<Body>) -> Response { web.router().oneshot(request).await.unwrap() }

#[tokio::test]
async fn index_serves_html_shell() {
    let (web, _) = app();
    let response = request(&web, Request::builder().uri("/").body(Body::empty()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    let body = body_text(response).await;
    assert!(body.contains("id=\"root\""), "dashboard html should mount the app: {body}");
}

#[tokio::test]
async fn state_and_notify_flow() {
    let (web, broker) = app();
    let _dev = broker.assume_role("dev-agent").unwrap();

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/notify")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"to":"dev-agent","subject":"heads up","body":"ship it"}"#.to_owned(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = request(&web, Request::builder().uri("/api/state").body(Body::empty()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let state: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(state["agents"][0]["role"], "dev-agent");
    assert_eq!(state["agents"][0]["online"], false);
    assert!(state["agents"][0]["gone_for_seconds"].is_u64());
    assert_eq!(state["messages"][0]["from"], "human");
    assert_eq!(state["messages"][0]["recipient"], "dev-agent");
    assert_eq!(state["messages"][0]["subject"], "heads up");
    assert_eq!(state["messages"][0]["state"], "unread");
}

#[tokio::test]
async fn notify_rejects_bad_input() {
    let (web, broker) = app();
    let _dev = broker.assume_role("dev-agent").unwrap();
    let _human = broker.assume_role("human").unwrap();

    for body in [
        r#"{"from":"human","to":"dev-agent","subject":"hi","body":"x"}"#,
        r#"{"to":"bad/role","subject":"hi","body":"x"}"#,
    ] {
        let response = request(
            &web,
            Request::builder()
                .method("POST")
                .uri("/api/notify")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "body: {body}");
    }
}

#[tokio::test]
async fn notify_subject_is_optional() {
    let (web, broker) = app();
    let _dev = broker.assume_role("dev-agent").unwrap();

    for body in [
        r#"{"to":"dev-agent","body":"no subject"}"#,
        r#"{"to":"dev-agent","subject":"","body":"empty subject"}"#,
        r#"{"to":"dev-agent","subject":"   ","body":"whitespace subject"}"#,
    ] {
        let response = request(
            &web,
            Request::builder()
                .method("POST")
                .uri("/api/notify")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "body: {body}");
    }

    let response = request(&web, Request::builder().uri("/api/state").body(Body::empty()).unwrap()).await;
    let state: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    let messages = state["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 3);
    assert!(messages.iter().all(|entry| entry["subject"] == ""));
}

#[tokio::test]
async fn requeue_endpoint_requeues_held_mail() {
    let broker = RoostBroker::new(
        SqliteStore::open_in_memory().unwrap(),
        RoostConfig {
            roles_dir: PathBuf::from("/nonexistent"),
            max_hops: 0,
            token_idle_timeout_secs: roost_core::DEFAULT_TOKEN_IDLE_TIMEOUT_SECS,
        },
    );
    let web = ControlTowerWeb::new(broker.clone());
    let alice = broker.assume_role("alice").unwrap();
    let bob = broker.assume_role("bob").unwrap();
    let first = broker.send_message(&alice.token, "bob", "ping", "hello", None).unwrap();
    let reply = broker
        .send_message(&bob.token, "alice", "re: ping", "hi", Some(first.id))
        .unwrap();
    assert!(reply.needs_human);

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/requeue")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"role":"alice"}"#.to_owned()))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(body["requeued"], 1);

    match broker.wait_for_messages(&alice.token, Some(100)).await.unwrap() {
        roost_broker::WaitOutcome::Messages(messages) => assert_eq!(messages[0].id, reply.id),
        other => panic!("expected requeued message, got {other:?}"),
    }
}

#[tokio::test]
async fn broadcast_rows_carry_their_recipient() {
    let (web, broker) = app();
    let alice = broker.assume_role("alice").unwrap();
    let _bob = broker.assume_role("bob").unwrap();
    let _carol = broker.assume_role("carol").unwrap();
    broker
        .send_message(&alice.token, "*", "announcement", "all hands", None)
        .unwrap();

    let response = request(&web, Request::builder().uri("/api/state").body(Body::empty()).unwrap()).await;
    let state: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    let recipients: Vec<&str> = state["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry["recipient"].as_str())
        .collect();
    assert!(recipients.contains(&"bob"));
    assert!(recipients.contains(&"carol"));
    assert!(!recipients.contains(&"alice"));
}
