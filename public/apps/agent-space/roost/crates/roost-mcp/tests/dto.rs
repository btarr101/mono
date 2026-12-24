use std::path::PathBuf;

use roost_broker::prelude::*;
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
    assert_eq!(required_fields::<CreateAgentRequest>(), vec!["id"]);
    assert_eq!(required_fields::<AgentIdRequest>(), vec!["id"]);
    let send = required_fields::<SendToAgentRequest>();
    for field in ["to", "body"] {
        assert!(send.contains(&field.to_owned()), "send_to_agent should require {field}");
    }
    for field in ["subject", "source", "kind", "payload", "coalesce_key", "dedupe_key"] {
        assert!(!send.contains(&field.to_owned()), "send_to_agent should not require {field}");
    }
    assert_eq!(required_fields::<ReadNotificationsRequest>(), vec!["agent"]);
    assert!(required_fields::<ListManagedAgentsRequest>().is_empty());
}

fn server() -> RoostMcpServer {
    let store = std::sync::Arc::new(SqliteStore::open_in_memory().unwrap());
    let host = std::sync::Arc::new(FakeThreadHost::new());
    let orchestrator = std::sync::Arc::new(AgentOrchestrator::new(store, PathBuf::from("/nonexistent"), host));
    RoostMcpServer::new(orchestrator)
}


#[tokio::test]
async fn handlers_create_agents_and_resolve_roles_or_ids() {
    let server = server();
    let created = server
        .create_agent(rmcp::handler::server::wrapper::Parameters(CreateAgentRequest {
            id: "kiwi".to_owned(),
            display_name: None,
            role: Some("qa".to_owned()),
            instructions: None,
            workspace: Some(".".to_owned()),
            profile: None,
            model: None,
            autostart: Some(false),
        }))
        .await
        .unwrap();
    let created: serde_json::Value = serde_json::from_str(&created).unwrap();
    assert_eq!(created["id"], "kiwi");
    assert_eq!(created["role"], "qa");

    let sent = server
        .send_to_agent(rmcp::handler::server::wrapper::Parameters(SendToAgentRequest {
            to: "qa".to_owned(),
            subject: Some("ping".to_owned()),
            body: "hello".to_owned(),
            source: None,
            kind: None,
            payload: None,
            coalesce_key: None,
            dedupe_key: None,
        }))
        .await
        .unwrap();
    let sent: serde_json::Value = serde_json::from_str(&sent).unwrap();
    assert_eq!(sent["accepted"], true);

    let read = server
        .read_notifications(rmcp::handler::server::wrapper::Parameters(ReadNotificationsRequest {
            agent: "qa".to_owned(),
            limit: Some(5),
        }))
        .await
        .unwrap();
    let read: serde_json::Value = serde_json::from_str(&read).unwrap();
    assert_eq!(read["notifications"][0]["agent_id"], "kiwi");
}

#[tokio::test]
async fn handlers_map_broker_errors() {
    let server = server();
    let error = server
        .start_agent(rmcp::handler::server::wrapper::Parameters(AgentIdRequest {
            id: "missing".to_owned(),
        }))
        .await
        .unwrap_err();
    assert!(error.contains("unknown agent"));
}
