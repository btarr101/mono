use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use control_tower_plugin::{ControlTowerPluginHost, PluginFailure, PluginStatus};
use serde_json::{Value, json};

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
