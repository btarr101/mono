use std::{
    collections::HashMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use control_tower_plugin::{ControlTowerPluginClient, ControlTowerPluginHost, PluginFailure, PluginStatus};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{sleep, timeout},
};

fn temporary_directory() -> PathBuf {
    static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("control-tower-plugin-{}-{sequence}", std::process::id()));
    fs::create_dir(&path).unwrap();
    path
}

fn write_manifest(manifest_path: &Path, plugins: Vec<Value>) {
    fs::write(manifest_path, serde_json::to_vec(&json!({ "plugins": plugins })).unwrap()).unwrap();
}

fn plugin_definition(executable: &Path, id: &str, ui_path: &str, args: Vec<String>) -> Value {
    json!({
        "id": id,
        "title": "Fixture plugin",
        "executable": executable,
        "args": args,
        "ui_path": ui_path,
    })
}

fn copy_fixture(root: &Path) -> PathBuf {
    let bin_dir = root.join("target").join("debug");
    fs::create_dir_all(&bin_dir).unwrap();
    let executable = bin_dir.join(format!("test-plugin{}", std::env::consts::EXE_SUFFIX));
    fs::copy(env!("CARGO_BIN_EXE_control-tower-test-plugin"), &executable).unwrap();
    executable
}

async fn direct_invoke_with_token(port: u16, token: &str) -> u16 {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let body = br#"{"operation":"echo","input":{"message":"unauthorized"}}"#;
    let request = format!(
        "POST /api/plugin/invoke HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    stream.write_all(body).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    std::str::from_utf8(&response)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

#[tokio::test]
async fn loads_plugins_from_manifest_and_runs_binary_outside_its_directory() {
    let root = temporary_directory();
    let executable = copy_fixture(&root);
    let manifest_path = root.join("plugins.json");
    write_manifest(
        &manifest_path,
        vec![plugin_definition(&executable, "fixture", "/panel", vec![])],
    );

    let host = ControlTowerPluginHost::load(Some(&manifest_path)).await.unwrap();
    let plugins = host.list().await;
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0].id, "fixture");
    assert_eq!(plugins[0].status, PluginStatus::Available);
    let ui_url = plugins[0].ui_url.as_deref().unwrap();
    let port = ui_url
        .strip_prefix("http://127.0.0.1:")
        .and_then(|url| url.strip_suffix("/panel"))
        .unwrap()
        .parse::<u16>()
        .unwrap();
    assert_ne!(port, 0);

    host.shutdown().await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn dropping_host_stops_bridge_and_plugins_without_shutdown() {
    let root = temporary_directory();
    let executable = copy_fixture(&root);
    let manifest_path = root.join("plugins.json");
    write_manifest(
        &manifest_path,
        vec![plugin_definition(&executable, "fixture", "/panel", vec![])],
    );

    let host = ControlTowerPluginHost::load(Some(&manifest_path)).await.unwrap();
    let ui_url = host.list().await[0].ui_url.clone().unwrap();
    let port = ui_url
        .strip_prefix("http://127.0.0.1:")
        .and_then(|address| address.strip_suffix("/panel"))
        .unwrap()
        .parse::<u16>()
        .unwrap();

    drop(host);
    timeout(Duration::from_secs(3), async {
        loop {
            if TcpStream::connect(("127.0.0.1", port)).await.is_err() {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("plugin should stop when its host is dropped");
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn plugins_discover_and_invoke_permitted_operations_through_the_host_bridge() {
    let root = temporary_directory();
    let executable = copy_fixture(&root);
    let manifest_path = root.join("plugins.json");
    let mut caller = plugin_definition(&executable, "caller", "/caller", vec![]);
    caller["invoke"] = json!(["target"]);
    let blocked_caller = plugin_definition(&executable, "blocked-caller", "/blocked-caller", vec![]);
    let mut target = plugin_definition(&executable, "target", "/target", vec![]);
    target["operations"] = json!(["echo"]);
    write_manifest(&manifest_path, vec![caller, blocked_caller, target]);

    let bridge_info = root.join("caller-bridge.json");
    let blocked_bridge_info = root.join("blocked-bridge.json");
    let environments = HashMap::from([
        (
            "caller".to_owned(),
            vec![(OsString::from("CT_TEST_BRIDGE_INFO_PATH"), bridge_info.as_os_str().to_owned())],
        ),
        (
            "blocked-caller".to_owned(),
            vec![(
                OsString::from("CT_TEST_BRIDGE_INFO_PATH"),
                blocked_bridge_info.as_os_str().to_owned(),
            )],
        ),
    ]);
    let host = ControlTowerPluginHost::load_with_env(Some(&manifest_path), &environments)
        .await
        .unwrap();

    let credentials: Value = serde_json::from_slice(&fs::read(&bridge_info).unwrap()).unwrap();
    let bridge_address = credentials["url"]
        .as_str()
        .unwrap()
        .strip_prefix("http://")
        .unwrap()
        .parse()
        .unwrap();
    let client = ControlTowerPluginClient::new(
        bridge_address,
        credentials["id"].as_str().unwrap(),
        credentials["token"].as_str().unwrap(),
    )
    .unwrap();
    let plugins = client.list_plugins().await.unwrap();
    let target = plugins.iter().find(|plugin| plugin.id == "target").unwrap();
    assert_eq!(target.operations, ["echo"]);
    assert_eq!(target.status, PluginStatus::Available);

    let input = json!({ "message": "hello" });
    let result: Value = client.invoke("target", "echo", &input).await.unwrap();
    assert_eq!(result, input);
    let blocked_credentials: Value = serde_json::from_slice(&fs::read(blocked_bridge_info).unwrap()).unwrap();
    let target_port = target
        .ui_url
        .as_deref()
        .unwrap()
        .strip_prefix("http://127.0.0.1:")
        .and_then(|address| address.split_once('/').map(|(port, _)| port))
        .unwrap()
        .parse::<u16>()
        .unwrap();
    assert_eq!(
        direct_invoke_with_token(target_port, blocked_credentials["token"].as_str().unwrap()).await,
        401
    );
    let forbidden_target = client.invoke::<_, Value>("caller", "echo", &input).await.unwrap_err();
    assert!(forbidden_target.to_string().contains("HTTP status 403"));
    let undeclared_operation = client.invoke::<_, Value>("target", "not-declared", &input).await.unwrap_err();
    assert!(undeclared_operation.to_string().contains("HTTP status 403"));

    let invalid_client = ControlTowerPluginClient::new(bridge_address, "caller", "invalid-token").unwrap();
    let unauthorized = invalid_client.list_plugins().await.unwrap_err();
    assert!(unauthorized.to_string().contains("HTTP status 401"));

    host.shutdown().await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn unhealthy_running_plugin_is_marked_unavailable_and_can_recover() {
    let root = temporary_directory();
    let executable = copy_fixture(&root);
    let manifest_path = root.join("plugins.json");
    let unhealthy = root.join("unhealthy");
    write_manifest(
        &manifest_path,
        vec![plugin_definition(
            &executable,
            "fixture",
            "/panel",
            vec![unhealthy.to_string_lossy().into_owned()],
        )],
    );

    let host = ControlTowerPluginHost::load(Some(&manifest_path)).await.unwrap();
    assert_eq!(host.list().await[0].status, PluginStatus::Available);

    fs::write(&unhealthy, "unhealthy").unwrap();
    let plugin = host.list().await.remove(0);
    assert_eq!(plugin.status, PluginStatus::Unavailable);
    assert_eq!(plugin.failure, Some(PluginFailure::HealthCheckFailed));

    fs::remove_file(&unhealthy).unwrap();
    let plugin = host.list().await.remove(0);
    assert_eq!(plugin.status, PluginStatus::Available);
    assert_eq!(plugin.failure, None);

    host.shutdown().await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn discovers_namespaced_mcp_tools_from_available_plugins() {
    let root = temporary_directory();
    let executable = copy_fixture(&root);
    let manifest_path = root.join("plugins.json");
    write_manifest(
        &manifest_path,
        vec![
            plugin_definition(&executable, "fixture-tool", "/panel", vec![]),
            plugin_definition(&root.join("missing-plugin"), "missing", "/missing", vec![]),
        ],
    );

    let host = ControlTowerPluginHost::load(Some(&manifest_path)).await.unwrap();
    let tools = host.list_tools().await;
    assert_eq!(tools.len(), 1);
    let tool = &tools[0];
    assert_eq!(tool.plugin_id, "fixture-tool");
    assert_eq!(tool.name, "fixture_tool__echo");
    assert_eq!(tool.description.as_deref(), Some("Echo the supplied message."));
    assert_eq!(tool.input_schema["required"], json!(["message"]));

    host.shutdown().await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn rejects_plugin_manifests_with_colliding_tool_namespaces() {
    let root = temporary_directory();
    let executable = root.join("unused-plugin");
    let manifest_path = root.join("plugins.json");
    write_manifest(
        &manifest_path,
        vec![
            plugin_definition(&executable, "fixture-tool", "/one", vec![]),
            plugin_definition(&executable, "fixture_tool", "/two", vec![]),
        ],
    );

    let error = match ControlTowerPluginHost::load(Some(&manifest_path)).await {
        Ok(_) => panic!("colliding plugin namespaces should be rejected"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("colliding MCP tool namespaces"), "{error}");
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn invalid_plugin_entries_are_reported_unavailable() {
    let root = temporary_directory();
    let manifest_path = root.join("plugins.json");
    write_manifest(
        &manifest_path,
        vec![
            json!({
                "id": "invalid/id",
                "title": "Invalid plugin",
                "executable": "target/debug/unused",
                "ui_path": "/"
            }),
            plugin_definition(&root.join("missing-binary"), "missing", "/", vec![]),
        ],
    );

    let host = ControlTowerPluginHost::load(Some(&manifest_path)).await.unwrap();
    let plugins = host.list().await;
    assert_eq!(plugins.len(), 2);
    let invalid = plugins.iter().find(|plugin| plugin.id == "invalid/id").unwrap();
    assert_eq!(invalid.status, PluginStatus::Unavailable);
    assert_eq!(invalid.failure, Some(PluginFailure::InvalidManifest));
    let missing = plugins.iter().find(|plugin| plugin.id == "missing").unwrap();
    assert_eq!(missing.status, PluginStatus::Unavailable);
    assert_eq!(missing.failure, Some(PluginFailure::InvalidExecutable));

    host.shutdown().await;
    fs::remove_dir_all(root).unwrap();
}
