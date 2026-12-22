use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use control_tower_plugin::{ControlTowerPluginHost, PluginFailure, PluginStatus};
use serde_json::json;

fn temporary_directory() -> PathBuf {
    static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("control-tower-plugin-{}-{sequence}", std::process::id()));
    fs::create_dir(&path).unwrap();
    path
}

fn write_manifest(plugin_dir: &Path, executable: &str, id: &str, ui_path: &str) {
    write_manifest_with_args(plugin_dir, executable, id, ui_path, vec![]);
}

fn write_manifest_with_args(plugin_dir: &Path, executable: &str, id: &str, ui_path: &str, args: Vec<String>) {
    fs::write(
        plugin_dir.join("plugin.json"),
        serde_json::to_vec(&json!({
            "id": id,
            "title": "Fixture plugin",
            "executable": executable,
            "args": args,
            "ui_path": ui_path,
        }))
        .unwrap(),
    )
    .unwrap();
}

#[tokio::test]
async fn starts_plugin_and_reports_its_separate_origin_ui_url() {
    let root = temporary_directory();
    let plugin_dir = root.join("fixture");
    let bin_dir = plugin_dir.join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let executable_relative = format!("bin/test-plugin{}", std::env::consts::EXE_SUFFIX);
    fs::copy(
        env!("CARGO_BIN_EXE_control-tower-test-plugin"),
        plugin_dir.join(&executable_relative),
    )
    .unwrap();
    write_manifest(&plugin_dir, &executable_relative, "fixture", "/panel");

    let host = ControlTowerPluginHost::load(Some(&root)).await.unwrap();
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
    let plugin_dir = root.join("fixture");
    let bin_dir = plugin_dir.join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let executable_relative = format!("bin/test-plugin{}", std::env::consts::EXE_SUFFIX);
    fs::copy(
        env!("CARGO_BIN_EXE_control-tower-test-plugin"),
        plugin_dir.join(&executable_relative),
    )
    .unwrap();
    let unhealthy = root.join("unhealthy");
    write_manifest_with_args(
        &plugin_dir,
        &executable_relative,
        "fixture",
        "/panel",
        vec![unhealthy.to_string_lossy().into_owned()],
    );

    let host = ControlTowerPluginHost::load(Some(&root)).await.unwrap();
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
async fn invalid_manifest_and_executable_escape_are_reported_unavailable() {
    let root = temporary_directory();
    let invalid_dir = root.join("invalid");
    fs::create_dir_all(&invalid_dir).unwrap();
    fs::write(invalid_dir.join("plugin.json"), b"not json").unwrap();

    let escape_dir = root.join("escape");
    fs::create_dir_all(&escape_dir).unwrap();
    write_manifest(&escape_dir, "../outside", "escape", "/");

    let host = ControlTowerPluginHost::load(Some(&root)).await.unwrap();
    let plugins = host.list().await;
    assert_eq!(plugins.len(), 2);
    let escape = plugins.iter().find(|plugin| plugin.id == "escape").unwrap();
    assert_eq!(escape.status, PluginStatus::Unavailable);
    assert_eq!(escape.failure, Some(PluginFailure::InvalidExecutable));

    let invalid = plugins.iter().find(|plugin| plugin.id == "invalid").unwrap();
    assert_eq!(invalid.status, PluginStatus::Unavailable);
    assert_eq!(invalid.failure, Some(PluginFailure::InvalidManifest));

    host.shutdown().await;
    fs::remove_dir_all(root).unwrap();
}
