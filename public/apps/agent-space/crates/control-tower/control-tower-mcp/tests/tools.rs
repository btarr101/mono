use std::path::PathBuf;

use control_tower_mcp::ControlTowerMcpServer;
use rmcp::handler::server::wrapper::Parameters;
use roost_broker::RoostBroker;
use roost_core::RoostConfig;
use roost_mcp::prelude::{AssumeRoleRequest, ListAgentsRequest};
use roost_store::SqliteStore;

fn server() -> ControlTowerMcpServer {
    let broker = RoostBroker::new(
        SqliteStore::open_in_memory().unwrap(),
        RoostConfig {
            roles_dir: PathBuf::from("/nonexistent"),
            max_hops: roost_core::DEFAULT_MAX_HOPS,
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
}
