use std::path::PathBuf;

use rmcp::handler::server::wrapper::Parameters;
use roost_broker::{RoostBroker, WaitOutcome};
use roost_core::prelude::*;
use roost_mcp::prelude::*;
use roost_store::SqliteStore;
use schemars::schema_for;

fn required_fields<T: schemars::JsonSchema>() -> Vec<String> {
    let schema = serde_json::to_value(schema_for!(T)).unwrap();
    schema["required"]
        .as_array()
        .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

#[test]
fn schemas_mark_optional_fields_optional() {
    assert_eq!(required_fields::<AssumeRoleRequest>(), vec!["role"]);

    assert_eq!(required_fields::<WaitForMessagesRequest>(), vec!["token"]);

    let send = required_fields::<SendMessageRequest>();
    for field in ["token", "to", "body"] {
        assert!(send.contains(&field.to_owned()), "send_message should require {field}");
    }
    for field in ["subject", "reply_to"] {
        assert!(!send.contains(&field.to_owned()), "send_message should not require {field}");
    }

    let read = required_fields::<ReadMessagesRequest>();
    assert_eq!(read, vec!["token"]);

    assert!(required_fields::<ListRolesRequest>().is_empty());
}

#[test]
fn wait_responses_serialize_the_pinned_shape() {
    let timeout = serde_json::to_value(WaitForMessagesResponse::from(WaitOutcome::Timeout)).unwrap();
    assert_eq!(timeout["status"], "timeout");
    assert_eq!(timeout["messages"], serde_json::json!([]));
    assert!(timeout["next_step"].as_str().unwrap().contains("again"));

    let revoked = serde_json::to_value(WaitForMessagesResponse::from(WaitOutcome::Revoked)).unwrap();
    assert_eq!(revoked["status"], "revoked");

    let messages = serde_json::to_value(WaitForMessagesResponse::from(WaitOutcome::Messages(Vec::new()))).unwrap();
    assert_eq!(messages["status"], "messages");
}

fn server() -> RoostMcpServer {
    let broker = RoostBroker::new(
        SqliteStore::open_in_memory().unwrap(),
        RoostConfig {
            roles_dir: PathBuf::from("/nonexistent"),
            max_hops: DEFAULT_MAX_HOPS,
            token_idle_timeout_secs: DEFAULT_TOKEN_IDLE_TIMEOUT_SECS,
        },
    );
    RoostMcpServer::new(broker)
}

#[tokio::test]
async fn handlers_map_broker_errors_without_leaking_tokens() {
    let server = server();
    let assumed = server
        .assume_role(Parameters(AssumeRoleRequest {
            role: "dev-agent".to_owned(),
        }))
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&assumed).unwrap();
    let token = value["token"].as_str().unwrap().to_owned();

    let bogus = "rk1.deadbeefdeadbeefdeadbeef";
    let error = server
        .send_message(Parameters(SendMessageRequest {
            token: bogus.to_owned(),
            to: "dev-agent".to_owned(),
            subject: Some("s".to_owned()),
            body: "b".to_owned(),
            reply_to: None,
        }))
        .await
        .unwrap_err();
    assert!(!error.contains(bogus));

    let error = server
        .send_message(Parameters(SendMessageRequest {
            token: token.clone(),
            to: "dev-agent".to_owned(),
            subject: Some(format!("leak {token}")),
            body: "b".to_owned(),
            reply_to: None,
        }))
        .await
        .unwrap_err();
    assert!(error.contains("tokens may not appear"));
    assert!(!error.contains(&token));
}
