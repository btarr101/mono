use std::path::PathBuf;

use control_tower_mcp::ControlTowerMcpServer;
use rmcp::{ServerHandler, handler::server::wrapper::Parameters};
use roost_broker::RoostBroker;
use roost_core::RoostConfig;
use roost_mcp::prelude::{AssumeRoleRequest, ListAgentsRequest, ListRolesRequest};
use roost_store::SqliteStore;

fn server() -> ControlTowerMcpServer {
    let broker = RoostBroker::new(
        SqliteStore::open_in_memory().unwrap(),
        RoostConfig {
            roles_dir: PathBuf::from("/nonexistent"),
            max_hops: roost_core::DEFAULT_MAX_HOPS,
            token_idle_timeout_secs: roost_core::DEFAULT_TOKEN_IDLE_TIMEOUT_SECS,
        },
    );
    ControlTowerMcpServer::new(broker)
}

#[tokio::test]
async fn prefixed_roost_tools_round_trip() {
    let server = server();

    let response = server
        .roost_assume_role(Parameters(AssumeRoleRequest {
            role: "dev-agent".to_owned(),
        }))
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&response).unwrap();
    assert_eq!(value["role"], "dev-agent");
    assert!(value["token"].as_str().unwrap().starts_with("rk1."));

    let agents = server.roost_list_agents(Parameters(ListAgentsRequest {})).await.unwrap();
    let value: serde_json::Value = serde_json::from_str(&agents).unwrap();
    assert_eq!(value["agents"][0]["role"], "dev-agent");
    assert_eq!(value["agents"][0]["online"], false);

    let roles = server.roost_list_roles(Parameters(ListRolesRequest {})).await.unwrap();
    let value: serde_json::Value = serde_json::from_str(&roles).unwrap();
    assert_eq!(value["roles"][0]["role"], "dev-agent");
    assert_eq!(value["roles"][0]["has_charter"], false);
}

#[test]
fn exposes_namespaced_tool_names_and_schemas() {
    let server = server();
    for name in [
        "roost__list_roles",
        "roost__assume_role",
        "roost__wait_for_messages",
        "roost__send_message",
        "roost__ack",
        "roost__read_messages",
        "roost__release_role",
        "roost__list_agents",
    ] {
        assert!(server.get_tool(name).is_some(), "missing registered tool {name}");
    }
    assert!(server.get_tool("assume_role").is_none());

    let tool = server.get_tool("roost__wait_for_messages").unwrap();
    let value = serde_json::to_value(&tool).unwrap();
    let required = value["inputSchema"]["required"].as_array().unwrap();
    assert!(required.iter().any(|field| field == "token"));
    assert!(!required.iter().any(|field| field == "timeout_ms"));
}
