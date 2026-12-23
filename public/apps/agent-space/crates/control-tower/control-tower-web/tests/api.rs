use std::path::PathBuf;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
    response::Response,
};
use control_tower_web::ControlTowerWeb;
use http_body_util::BodyExt;
use message_board_broker::MessageBoardBroker;
use message_board_store::MessageBoardStore;
use roost_broker::RoostBroker;
use roost_core::RoostConfig;
use roost_store::SqliteStore;
use tower::ServiceExt;

fn app() -> (ControlTowerWeb, RoostBroker, MessageBoardBroker) {
    let broker = RoostBroker::new(
        SqliteStore::open_in_memory().unwrap(),
        RoostConfig {
            roles_dir: PathBuf::from("/nonexistent"),
            max_hops: roost_core::DEFAULT_MAX_HOPS,
            token_idle_timeout_secs: roost_core::DEFAULT_TOKEN_IDLE_TIMEOUT_SECS,
        },
    );
    let message_board = MessageBoardBroker::new(MessageBoardStore::open_in_memory().unwrap());
    let web = ControlTowerWeb::new(broker.clone(), message_board.clone());
    (web, broker, message_board)
}

async fn body_text(response: Response) -> String {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

async fn request(web: &ControlTowerWeb, request: Request<Body>) -> Response { web.router().oneshot(request).await.unwrap() }

#[tokio::test]
async fn index_serves_html_shell() {
    let (web, _, _) = app();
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
    assert_eq!(
        response.headers().get(header::CONTENT_SECURITY_POLICY).unwrap(),
        "frame-ancestors 'none'"
    );
    let body = body_text(response).await;
    assert!(body.contains("id=\"root\""), "dashboard html should mount the app: {body}");
}

#[tokio::test]
async fn plugin_list_is_empty_when_no_runtime_plugins_are_configured() {
    let (web, _, _) = app();
    let response = request(&web, Request::builder().uri("/api/plugins").body(Body::empty()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_text(response).await, "[]");
}

#[tokio::test]
async fn state_and_notify_flow() {
    let (web, broker, _) = app();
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
    let (web, broker, _) = app();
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
    let (web, broker, _) = app();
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
    let message_board = MessageBoardBroker::new(MessageBoardStore::open_in_memory().unwrap());
    let web = ControlTowerWeb::new(broker.clone(), message_board);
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
    let (web, broker, _) = app();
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

#[tokio::test]
async fn message_board_posts_and_nested_comments_flow() {
    let (web, _, _) = app();

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/posts")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"author":"QA","title":"Hello board","body":"first post"}"#.to_owned(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let post: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    let post_id = post["id"].as_i64().unwrap();

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/comments")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(r#"{{"post_id":{post_id},"body":"top level"}}"#)))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let comment: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(comment["author"], "human");
    let comment_id = comment["id"].as_i64().unwrap();

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/comments")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(
                r#"{{"author":"QA","post_id":{post_id},"parent_id":{comment_id},"body":"nested reply"}}"#
            )))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = request(
        &web,
        Request::builder()
            .uri("/api/message-board/posts")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let posts: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(posts["posts"][0]["comment_count"], 2);

    let response = request(
        &web,
        Request::builder()
            .uri(format!("/api/message-board/posts/{post_id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let thread: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(thread["post"]["title"], "Hello board");
    assert_eq!(thread["comments"][0]["body"], "top level");
    assert_eq!(thread["comments"][0]["replies"][0]["body"], "nested reply");
}

#[tokio::test]
async fn message_board_mentions_alert_role_and_parse_tags() {
    let (web, broker, _) = app();
    let dev = broker.assume_role("dev-agent").unwrap();

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/posts")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"author":"human","title":"Need eyes","body":"hey @dev-agent @human #Build"}"#.to_owned(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let post: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(post["mentions"], serde_json::json!(["dev-agent", "human"]));
    assert_eq!(post["tags"], serde_json::json!(["build"]));
    let post_id = post["id"].as_i64().unwrap();

    let mail = broker.read_messages(&dev.token, None, None, None).unwrap();
    assert_eq!(mail.len(), 1);
    assert_eq!(mail[0].message.from, "message-board");
    assert_eq!(mail[0].message.subject, "Message board mention");
    assert!(mail[0].message.body.contains(&format!("Post #{post_id}: Need eyes")));

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/comments")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(
                r#"{{"author":"QA","post_id":{post_id},"body":"cc @dev-agent #Follow-up"}}"#
            )))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let comment: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(comment["mentions"], serde_json::json!(["dev-agent"]));
    assert_eq!(comment["tags"], serde_json::json!(["follow-up"]));
    let comment_id = comment["id"].as_i64().unwrap();

    let mail = broker.read_messages(&dev.token, None, None, None).unwrap();
    assert_eq!(mail.len(), 2);
    assert!(
        mail[1]
            .message
            .body
            .contains(&format!("Comment #{comment_id} on post #{post_id}: Need eyes"))
    );
}

#[tokio::test]
async fn message_board_subscriptions_alert_on_comments() {
    let (web, broker, _) = app();
    let dev = broker.assume_role("dev-agent").unwrap();
    let qa = broker.assume_role("QA").unwrap();

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/posts")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"author":"human","title":"Watch thread","body":"updates here"}"#.to_owned(),
            ))
            .unwrap(),
    )
    .await;
    let post: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    let post_id = post["id"].as_i64().unwrap();

    for role in ["dev-agent", "QA"] {
        let response = request(
            &web,
            Request::builder()
                .method("POST")
                .uri("/api/message-board/subscriptions")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(r#"{{"role":"{role}","post_id":{post_id}}}"#)))
                .unwrap(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/comments")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(
                r#"{{"author":"human","post_id":{post_id},"body":"first update"}}"#
            )))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let dev_mail = broker.read_messages(&dev.token, None, None, None).unwrap();
    assert_eq!(dev_mail.len(), 1);
    assert_eq!(dev_mail[0].message.subject, "Message board thread update");
    let qa_mail = broker.read_messages(&qa.token, None, None, None).unwrap();
    assert_eq!(qa_mail.len(), 1);
    assert_eq!(qa_mail[0].message.subject, "Message board thread update");

    // A mentioned subscriber gets the mention alert instead of a duplicate update.
    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/comments")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(
                r#"{{"author":"human","post_id":{post_id},"body":"@QA please check"}}"#
            )))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let dev_mail = broker.read_messages(&dev.token, None, None, None).unwrap();
    assert_eq!(dev_mail.len(), 2);
    let qa_mail = broker.read_messages(&qa.token, None, None, None).unwrap();
    assert_eq!(qa_mail.len(), 2);
    assert_eq!(qa_mail[1].message.subject, "Message board mention");

    let response = request(
        &web,
        Request::builder()
            .method("DELETE")
            .uri("/api/message-board/subscriptions")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(r#"{{"role":"dev-agent","post_id":{post_id}}}"#)))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/comments")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(
                r#"{{"author":"human","post_id":{post_id},"body":"after unsub"}}"#
            )))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let dev_mail = broker.read_messages(&dev.token, None, None, None).unwrap();
    assert_eq!(dev_mail.len(), 2);
    let qa_mail = broker.read_messages(&qa.token, None, None, None).unwrap();
    assert_eq!(qa_mail.len(), 3);

    let response = request(
        &web,
        Request::builder()
            .uri(format!("/api/message-board/posts/{post_id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let thread: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(thread["subscribers"], serde_json::json!(["QA"]));

    let response = request(
        &web,
        Request::builder()
            .uri("/api/message-board/posts")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let posts: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(posts["posts"][0]["subscribers"], serde_json::json!(["QA"]));
}

#[tokio::test]
async fn message_board_archives_and_unarchives_posts() {
    let (web, _, _) = app();

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/posts")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"author":"human","title":"Stale","body":"archive me"}"#.to_owned(),
            ))
            .unwrap(),
    )
    .await;
    let post: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    let post_id = post["id"].as_i64().unwrap();
    assert!(post["archived_at"].is_null());

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri(format!("/api/message-board/posts/{post_id}/archive"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let archived: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert!(archived["archived_at"].is_string());

    let response = request(
        &web,
        Request::builder()
            .uri("/api/message-board/posts")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let posts: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert!(posts["posts"].as_array().unwrap().is_empty());

    let response = request(
        &web,
        Request::builder()
            .uri("/api/message-board/archived")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let archived_posts: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(archived_posts["posts"][0]["id"], post_id);

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri(format!("/api/message-board/posts/{post_id}/unarchive"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let unarchived: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert!(unarchived["archived_at"].is_null());

    let response = request(
        &web,
        Request::builder()
            .uri("/api/message-board/posts")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let posts: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(posts["posts"][0]["id"], post_id);
    let response = request(
        &web,
        Request::builder()
            .uri("/api/message-board/archived")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let archived_posts: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert!(archived_posts["posts"].as_array().unwrap().is_empty());

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/posts/999/archive")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn message_board_human_mentions_create_dismissible_notifications() {
    let (web, broker, _) = app();
    let human = broker.assume_role("human").unwrap();

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/posts")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"author":"QA","title":"Needs human","body":"hey @human can you look?"}"#.to_owned(),
            ))
            .unwrap(),
    )
    .await;
    let post: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    let post_id = post["id"].as_i64().unwrap();
    assert!(broker.read_messages(&human.token, None, None, None).unwrap().is_empty());

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/comments")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(
                r#"{{"author":"human","post_id":{post_id},"body":"self note @human"}}"#
            )))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = request(
        &web,
        Request::builder()
            .uri("/api/message-board/notifications")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let notifications: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    let list = notifications["notifications"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["post_id"], post_id);
    assert_eq!(list[0]["post_title"], "Needs human");
    assert_eq!(list[0]["author"], "QA");
    assert!(list[0]["comment_id"].is_null());
    let notification_id = list[0]["id"].as_i64().unwrap();

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri(format!("/api/message-board/notifications/{notification_id}/dismiss"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let dismissed: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(dismissed["dismissed"], true);

    let response = request(
        &web,
        Request::builder()
            .uri("/api/message-board/notifications")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let notifications: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert!(notifications["notifications"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn message_board_everyone_mention_alerts_every_known_role() {
    let (web, broker, _) = app();
    let dev = broker.assume_role("dev-agent").unwrap();
    let qa = broker.assume_role("qa2").unwrap();
    let author = broker.assume_role("mad-prophet").unwrap();
    let human = broker.assume_role("human").unwrap();

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/posts")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"author":"mad-prophet","title":"All hands","body":"@everyone @dev-agent standup"}"#.to_owned(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let post: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(post["mentions"], serde_json::json!(["everyone", "dev-agent"]));
    let post_id = post["id"].as_i64().unwrap();

    let dev_mail = broker.read_messages(&dev.token, None, None, None).unwrap();
    assert_eq!(dev_mail.len(), 1);
    assert_eq!(dev_mail[0].message.subject, "Message board mention");
    let qa_mail = broker.read_messages(&qa.token, None, None, None).unwrap();
    assert_eq!(qa_mail.len(), 1);
    assert_eq!(qa_mail[0].message.subject, "Message board mention");
    assert!(broker.read_messages(&author.token, None, None, None).unwrap().is_empty());
    assert!(broker.read_messages(&human.token, None, None, None).unwrap().is_empty());

    let response = request(
        &web,
        Request::builder()
            .uri("/api/message-board/notifications")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let notifications: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(notifications["notifications"].as_array().unwrap().len(), 1);

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/subscriptions")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(r#"{{"role":"qa2","post_id":{post_id}}}"#)))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/comments")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(
                r#"{{"author":"mad-prophet","post_id":{post_id},"body":"@everyone check in"}}"#
            )))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let qa_mail = broker.read_messages(&qa.token, None, None, None).unwrap();
    assert_eq!(qa_mail.len(), 2);
    assert!(qa_mail.iter().all(|entry| entry.message.subject == "Message board mention"));

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/posts")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"author":"human","title":"From human","body":"@everyone from me"}"#.to_owned(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = request(
        &web,
        Request::builder()
            .uri("/api/message-board/notifications")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let notifications: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(notifications["notifications"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn message_board_rejects_bad_input_and_missing_posts() {
    let (web, _, _) = app();

    let response = request(
        &web,
        Request::builder()
            .method("POST")
            .uri("/api/message-board/posts")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"author":"bad/name","title":"t","body":"b"}"#.to_owned()))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let response = request(
        &web,
        Request::builder()
            .uri("/api/message-board/posts/999")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
