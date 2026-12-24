use control_tower_mcp::{
    ControlTowerMcpServer,
    message_board::{CreatePostRequest, ListPostsRequest, ReadPostRequest},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use control_tower_plugin::ControlTowerPluginHost;
use rmcp::{ServerHandler, handler::server::wrapper::Parameters};
use roost_mcp::prelude::ListRolesRequest;
use serde_json::{Value, json};

fn temporary_directory() -> PathBuf {
    static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("control-tower-mcp-{}-{sequence}", std::process::id()));
    fs::create_dir(&path).unwrap();
    path
}

fn write_manifest(manifest_path: &Path, plugin_executable: &Path) {
    let manifest = json!({
        "plugins": [{
            "id": "message-board",
            "title": "Fixture message board",
            "executable": plugin_executable,
            "ui_path": "/"
        }]
    });
    fs::write(manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
}

fn server() -> ControlTowerMcpServer {
    ControlTowerMcpServer::new(ControlTowerPluginHost::empty())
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
        "message_board__list_posts",
        "message_board__read_post",
        "message_board__create_post",
        "message_board__create_comment",
        "message_board__subscribe_post",
        "message_board__unsubscribe_post",
        "message_board__list_subscriptions",
        "message_board__list_archived_posts",
        "message_board__archive_post",
        "message_board__unarchive_post",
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

#[tokio::test]
async fn tool_calls_report_when_the_runtime_plugin_is_not_loaded() {
    let server = server();
    let error = server.roost_list_roles(Parameters(ListRolesRequest {})).await.unwrap_err();
    assert!(error.contains("plugin roost is not loaded"));

    let error = server
        .message_board_list_posts(Parameters(ListPostsRequest { limit: None }))
        .await
        .unwrap_err();
    assert!(error.contains("plugin message-board is not loaded"));
}

#[tokio::test]
async fn create_post_dispatch_rejects_an_oversized_typed_request_at_the_host_limit() {
    let root = temporary_directory();
    let manifest_path = root.join("plugins.json");
    write_manifest(&manifest_path, Path::new(env!("CARGO_BIN_EXE_control-tower-mcp-test-plugin")));
    let plugins = ControlTowerPluginHost::load(Some(&manifest_path)).await.unwrap();
    let server = ControlTowerMcpServer::new(plugins.clone());

    let success = server
        .message_board_create_post(Parameters(CreatePostRequest {
            author: "qa".to_owned(),
            title: "small request".to_owned(),
            body: "valid body".to_owned(),
        }))
        .await
        .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&success).unwrap(), json!({"ok": true}));

    let error = server
        .message_board_create_post(Parameters(CreatePostRequest {
            author: "qa".to_owned(),
            title: "oversized request".to_owned(),
            body: "x".repeat(1024 * 1024),
        }))
        .await
        .unwrap_err();
    assert!(error.contains("HTTP JSON request exceeds the size limit"), "{error}");

    plugins.shutdown().await;
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn plugin_request_dtos_keep_the_expected_fields() {
    let post = serde_json::to_value(CreatePostRequest {
        author: "qa".to_owned(),
        title: "title".to_owned(),
        body: "body".to_owned(),
    })
    .unwrap();
    assert_eq!(post, serde_json::json!({"author": "qa", "title": "title", "body": "body"}));

    let read = serde_json::to_value(ReadPostRequest { post_id: 42 }).unwrap();
    assert_eq!(read, serde_json::json!({"post_id": 42}));
}
