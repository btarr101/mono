use control_tower_mcp::ControlTowerMcpServer;
use control_tower_plugin::ControlTowerPluginHost;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

fn temporary_directory() -> PathBuf {
    static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("control-tower-mcp-{}-{sequence}", std::process::id()));
    fs::create_dir(&path).unwrap();
    path
}

fn write_manifest(manifest_path: &Path, plugins: Value) {
    let manifest = json!({ "plugins": plugins });
    fs::write(manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
}

fn fixture_plugin() -> Value {
    json!({
        "id": "message-board",
        "title": "Fixture message board",
        "executable": Path::new(env!("CARGO_BIN_EXE_control-tower-mcp-test-plugin")),
        "ui_path": "/"
    })
}

#[tokio::test]
async fn lists_tools_advertised_by_plugins() {
    let root = temporary_directory();
    let manifest_path = root.join("plugins.json");
    write_manifest(&manifest_path, json!([fixture_plugin()]));
    let plugins = ControlTowerPluginHost::load(Some(&manifest_path)).await.unwrap();
    let server = ControlTowerMcpServer::new(plugins.clone());

    let tools = server.tools().await;
    assert_eq!(tools.len(), 1);
    let tool = &tools[0];
    assert_eq!(tool.name, "message_board__create_post");
    assert_eq!(tool.description.as_deref(), Some("Create a post"));
    let required = tool.input_schema["properties"].as_object().unwrap();
    assert!(required.contains_key("author"));
    assert!(required.contains_key("title"));
    assert!(required.contains_key("body"));

    plugins.shutdown().await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn unavailable_plugins_and_empty_hosts_expose_no_tools() {
    let empty = ControlTowerMcpServer::new(ControlTowerPluginHost::empty());
    assert!(empty.tools().await.is_empty());
    let error = empty.call("roost__create_agent", json!({})).await.unwrap_err();
    assert!(error.contains("no plugin is registered for tool roost__create_agent"), "{error}");
    let error = empty.call("create_agent", json!({})).await.unwrap_err();
    assert!(error.contains("expected <plugin>__<tool>"), "{error}");

    let root = temporary_directory();
    let manifest_path = root.join("plugins.json");
    let mut missing = fixture_plugin();
    missing["executable"] = json!(root.join("missing-plugin"));
    write_manifest(&manifest_path, json!([missing]));
    let plugins = ControlTowerPluginHost::load(Some(&manifest_path)).await.unwrap();
    let server = ControlTowerMcpServer::new(plugins.clone());
    assert!(server.tools().await.is_empty());
    let error = server
        .call("message_board__create_post", json!({ "author": "qa", "title": "t", "body": "b" }))
        .await
        .unwrap_err();
    assert!(error.contains("unavailable"), "{error}");

    plugins.shutdown().await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn call_routes_to_the_owning_plugin_and_enforces_host_limits() {
    let root = temporary_directory();
    let manifest_path = root.join("plugins.json");
    write_manifest(&manifest_path, json!([fixture_plugin()]));
    let plugins = ControlTowerPluginHost::load(Some(&manifest_path)).await.unwrap();
    let server = ControlTowerMcpServer::new(plugins.clone());

    let result = server
        .call(
            "message_board__create_post",
            json!({ "author": "qa", "title": "small request", "body": "valid body" }),
        )
        .await
        .unwrap();
    assert_eq!(result, json!({ "ok": true }));

    let error = server
        .call(
            "message_board__create_post",
            json!({ "author": "qa", "title": "oversized request", "body": "x".repeat(1024 * 1024) }),
        )
        .await
        .unwrap_err();
    assert!(error.contains("HTTP JSON request exceeds the size limit"), "{error}");

    plugins.shutdown().await;
    fs::remove_dir_all(root).unwrap();
}
