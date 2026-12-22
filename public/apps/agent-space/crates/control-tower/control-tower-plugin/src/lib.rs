//! Generic runtime plugin discovery and lifecycle for the Control Tower dashboard.

use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    process::{Child, Command},
    sync::Mutex,
    time::{Instant, sleep, timeout},
};

const MANIFEST_FILE: &str = "plugin.json";
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_PLUGINS: usize = 32;
const MAX_READY_LINE_BYTES: usize = 128;
const STARTUP_TIMEOUT: Duration = Duration::from_secs(5);
const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);
const HEALTH_PROBE_TIMEOUT: Duration = Duration::from_millis(300);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PluginInfo {
    pub id: String,
    pub title: String,
    pub status: PluginStatus,
    pub ui_url: Option<String>,
    pub failure: Option<PluginFailure>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginStatus {
    Available,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginFailure {
    InvalidManifest,
    InvalidExecutable,
    LaunchFailed,
    StartupTimeout,
    InvalidReadiness,
    HealthCheckFailed,
    ProcessExited,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PluginManifest {
    id: String,
    title: String,
    executable: PathBuf,
    #[serde(default)]
    args: Vec<String>,
    ui_path: String,
}

struct ManagedPlugin {
    info: PluginInfo,
    child: Option<Child>,
    port: Option<u16>,
}

/// Owns child processes for explicitly configured runtime plugins.
#[derive(Clone, Default)]
pub struct ControlTowerPluginHost {
    plugins: Arc<Mutex<Vec<ManagedPlugin>>>,
}

impl ControlTowerPluginHost {
    pub fn empty() -> Self {
        Self::default()
    }

    /// Loads immediate child directories containing `plugin.json` and starts each plugin.
    /// Individual plugin failures are kept as unavailable entries; an invalid plugin root is fatal.
    pub async fn load(directory: Option<&Path>) -> Result<Self> {
        let Some(directory) = directory else {
            return Ok(Self::empty());
        };

        let root = fs::canonicalize(directory).with_context(|| format!("resolve plugin directory {}", directory.display()))?;
        if !root.is_dir() {
            bail!("plugin directory is not a directory: {}", directory.display());
        }

        let mut plugin_dirs = Vec::new();
        for entry in fs::read_dir(&root).with_context(|| format!("read plugin directory {}", root.display()))? {
            let entry = entry.context("read plugin directory entry")?;
            if entry.file_type().context("inspect plugin directory entry")?.is_dir() {
                plugin_dirs.push(entry.path());
            }
        }
        plugin_dirs.sort();
        plugin_dirs.retain(|plugin_dir| plugin_dir.join(MANIFEST_FILE).exists());
        if plugin_dirs.len() > MAX_PLUGINS {
            bail!("plugin directory exceeds the limit of {MAX_PLUGINS} manifests");
        }

        let plugins = join_all(plugin_dirs.iter().map(|plugin_dir| load_plugin(plugin_dir))).await;

        Ok(Self {
            plugins: Arc::new(Mutex::new(plugins)),
        })
    }

    /// Returns current plugin metadata after checking each running plugin's health endpoint.
    pub async fn list(&self) -> Vec<PluginInfo> {
        let probes = {
            let mut plugins = self.plugins.lock().await;
            plugins
                .iter_mut()
                .enumerate()
                .filter_map(|(index, plugin)| {
                    let exited = plugin.child.as_mut().is_some_and(|child| match child.try_wait() {
                        Ok(Some(_)) | Err(_) => true,
                        Ok(None) => false,
                    });
                    if exited {
                        plugin.child = None;
                        plugin.port = None;
                        plugin.info.status = PluginStatus::Unavailable;
                        plugin.info.ui_url = None;
                        plugin.info.failure = Some(PluginFailure::ProcessExited);
                    }
                    plugin.port.map(|port| (index, port))
                })
                .collect::<Vec<_>>()
        };

        let health = join_all(probes.iter().map(|(_, port)| async move {
            timeout(HEALTH_PROBE_TIMEOUT, health_probe(*port))
                .await
                .is_ok_and(|result| result.is_ok())
        }))
        .await;

        let mut plugins = self.plugins.lock().await;
        for ((index, port), healthy) in probes.into_iter().zip(health) {
            let plugin = &mut plugins[index];
            if plugin.port != Some(port) || plugin.child.is_none() {
                continue;
            }
            if healthy {
                plugin.info.status = PluginStatus::Available;
                plugin.info.failure = None;
            } else {
                plugin.info.status = PluginStatus::Unavailable;
                plugin.info.failure = Some(PluginFailure::HealthCheckFailed);
            }
        }

        plugins.iter().map(|plugin| plugin.info.clone()).collect()
    }

    /// Terminates managed children and waits briefly for each process to exit.
    pub async fn shutdown(&self) {
        let mut plugins = self.plugins.lock().await;
        for plugin in &mut *plugins {
            if let Some(mut child) = plugin.child.take() {
                if child.try_wait().ok().flatten().is_none() {
                    let _ = child.start_kill();
                    let _ = timeout(Duration::from_secs(2), child.wait()).await;
                }
            }
        }
    }
}

async fn load_plugin(plugin_dir: &Path) -> ManagedPlugin {
    let fallback_id = plugin_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "plugin".to_owned());
    let fallback_title = fallback_id.clone();
    let mut info = unavailable(fallback_id, fallback_title, PluginFailure::InvalidManifest);

    let manifest = match read_manifest(plugin_dir) {
        Ok(manifest) => manifest,
        Err((failure, error)) => {
            eprintln!("control-tower plugin {} unavailable: {error:#}", info.id);
            info.failure = Some(failure);
            return ManagedPlugin {
                info,
                child: None,
                port: None,
            };
        }
    };

    info.id.clone_from(&manifest.id);
    info.title.clone_from(&manifest.title);
    if let Err(error) = validate_manifest(&manifest) {
        eprintln!("control-tower plugin {} unavailable: {error:#}", info.id);
        info.failure = Some(PluginFailure::InvalidManifest);
        return ManagedPlugin {
            info,
            child: None,
            port: None,
        };
    }
    if plugin_dir.file_name().is_none_or(|name| name != manifest.id.as_str()) {
        eprintln!(
            "control-tower plugin {} unavailable: directory name must match plugin id",
            info.id
        );
        info.failure = Some(PluginFailure::InvalidManifest);
        return ManagedPlugin {
            info,
            child: None,
            port: None,
        };
    }

    let executable = match resolve_executable(plugin_dir, &manifest.executable) {
        Ok(executable) => executable,
        Err(error) => {
            eprintln!("control-tower plugin {} unavailable: {error:#}", info.id);
            info.failure = Some(PluginFailure::InvalidExecutable);
            return ManagedPlugin {
                info,
                child: None,
                port: None,
            };
        }
    };

    let mut child = match Command::new(&executable)
        .args(&manifest.args)
        .current_dir(plugin_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            eprintln!("control-tower plugin {} unavailable: {error}", info.id);
            info.failure = Some(PluginFailure::LaunchFailed);
            return ManagedPlugin {
                info,
                child: None,
                port: None,
            };
        }
    };

    let stdout = child.stdout.take().expect("stdout is piped");
    let readiness = timeout(STARTUP_TIMEOUT, read_ready_port(stdout)).await;
    let port = match readiness {
        Err(_) => {
            stop_child(&mut child).await;
            info.failure = Some(PluginFailure::StartupTimeout);
            return ManagedPlugin {
                info,
                child: None,
                port: None,
            };
        }
        Ok(Err(error)) => {
            eprintln!("control-tower plugin {} invalid readiness: {error:#}", info.id);
            stop_child(&mut child).await;
            info.failure = Some(PluginFailure::InvalidReadiness);
            return ManagedPlugin {
                info,
                child: None,
                port: None,
            };
        }
        Ok(Ok(port)) => port,
    };

    if !wait_for_health(port, &mut child).await {
        stop_child(&mut child).await;
        info.failure = Some(PluginFailure::HealthCheckFailed);
        return ManagedPlugin {
            info,
            child: None,
            port: None,
        };
    }

    info.status = PluginStatus::Available;
    info.ui_url = Some(format!("http://127.0.0.1:{port}{}", manifest.ui_path));
    info.failure = None;
    ManagedPlugin {
        info,
        child: Some(child),
        port: Some(port),
    }
}

fn read_manifest(plugin_dir: &Path) -> std::result::Result<PluginManifest, (PluginFailure, anyhow::Error)> {
    let manifest_path = plugin_dir.join(MANIFEST_FILE);
    let canonical = fs::canonicalize(&manifest_path)
        .with_context(|| format!("resolve manifest {}", manifest_path.display()))
        .map_err(|error| (PluginFailure::InvalidManifest, error))?;
    if !canonical.starts_with(plugin_dir) {
        return Err((
            PluginFailure::InvalidManifest,
            anyhow::anyhow!("manifest resolves outside the plugin directory"),
        ));
    }
    let metadata = fs::metadata(&canonical)
        .with_context(|| format!("inspect manifest {}", canonical.display()))
        .map_err(|error| (PluginFailure::InvalidManifest, error))?;
    if !metadata.is_file() || metadata.len() > MAX_MANIFEST_BYTES {
        return Err((
            PluginFailure::InvalidManifest,
            anyhow::anyhow!("manifest is not a regular file or exceeds the size limit"),
        ));
    }
    let mut contents = Vec::with_capacity(metadata.len() as usize);
    let file = fs::File::open(&canonical)
        .with_context(|| format!("open manifest {}", canonical.display()))
        .map_err(|error| (PluginFailure::InvalidManifest, error))?;
    file.take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut contents)
        .with_context(|| format!("read manifest {}", canonical.display()))
        .map_err(|error| (PluginFailure::InvalidManifest, error))?;
    if contents.len() as u64 > MAX_MANIFEST_BYTES {
        return Err((
            PluginFailure::InvalidManifest,
            anyhow::anyhow!("manifest exceeds the size limit"),
        ));
    }
    serde_json::from_slice(&contents)
        .context("parse plugin manifest JSON")
        .map_err(|error| (PluginFailure::InvalidManifest, error))
}

fn validate_manifest(manifest: &PluginManifest) -> Result<()> {
    if !valid_id(&manifest.id) {
        bail!("plugin id must be 1-64 lowercase ASCII letters, digits, or hyphens and start with a letter or digit");
    }
    if manifest.title.trim().is_empty() || manifest.title.chars().count() > 120 || manifest.title.chars().any(char::is_control) {
        bail!("plugin title must be non-empty and at most 120 characters");
    }
    if manifest.args.len() > 64 || manifest.args.iter().any(|arg| arg.len() > 4096) {
        bail!("plugin argument list exceeds its configured limit");
    }
    if !valid_ui_path(&manifest.ui_path) {
        bail!("plugin ui_path must be a safe absolute path without query, fragment, or parent segments");
    }
    Ok(())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn valid_ui_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && path.is_ascii()
        && path
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "/-_.~".contains(character))
        && path.split('/').all(|segment| segment != "." && segment != "..")
}

fn resolve_executable(plugin_dir: &Path, executable: &Path) -> Result<PathBuf> {
    if executable.is_absolute()
        || executable.components().any(|part| match part {
            Component::Normal(_) => false,
            Component::CurDir | Component::ParentDir | Component::RootDir | Component::Prefix(_) => true,
        })
    {
        bail!("executable must be a relative path using normal path components");
    }
    let canonical = fs::canonicalize(plugin_dir.join(executable)).context("resolve plugin executable")?;
    if !canonical.starts_with(plugin_dir) {
        bail!("executable resolves outside its plugin directory");
    }
    if !canonical.is_file() {
        bail!("executable is not a regular file");
    }
    Ok(canonical)
}

async fn read_ready_port(mut stdout: tokio::process::ChildStdout) -> Result<u16> {
    let mut line = Vec::with_capacity(64);
    let mut byte = [0_u8; 1];
    loop {
        let read = stdout.read(&mut byte).await.context("read plugin readiness line")?;
        if read == 0 {
            bail!("plugin closed stdout before readiness");
        }
        line.push(byte[0]);
        if line.len() > MAX_READY_LINE_BYTES {
            bail!("plugin readiness line exceeds the size limit");
        }
        if byte[0] == b'\n' {
            break;
        }
    }

    let line = std::str::from_utf8(&line).context("plugin readiness line is not UTF-8")?;
    let mut fields = line.trim_end_matches(['\r', '\n']).split_ascii_whitespace();
    if fields.next() != Some("CT_PLUGIN_READY") || fields.next() != Some("1") {
        bail!("plugin readiness protocol is incompatible");
    }
    let port = fields
        .next()
        .context("plugin readiness has no port")?
        .parse::<u16>()
        .context("plugin readiness port is invalid")?;
    if port == 0 || fields.next().is_some() {
        bail!("plugin readiness has an invalid port or extra fields");
    }
    Ok(port)
}

async fn wait_for_health(port: u16, child: &mut Child) -> bool {
    let deadline = Instant::now() + HEALTH_TIMEOUT;
    loop {
        if child.try_wait().ok().flatten().is_some() {
            return false;
        }
        match timeout(HEALTH_PROBE_TIMEOUT, health_probe(port)).await {
            Ok(Ok(())) => return true,
            Ok(Err(_)) | Err(_) => {}
        }
        if Instant::now() >= deadline {
            return false;
        }
        sleep(Duration::from_millis(50)).await;
    }
}

async fn health_probe(port: u16) -> Result<()> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .context("connect to plugin health endpoint")?;
    stream
        .write_all(b"GET /healthz HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .await
        .context("send plugin health request")?;

    let mut status_line = Vec::with_capacity(64);
    let mut byte = [0_u8; 1];
    loop {
        let read = stream.read(&mut byte).await.context("read plugin health response")?;
        if read == 0 {
            bail!("plugin closed health response before status line");
        }
        status_line.push(byte[0]);
        if status_line.len() > 256 {
            bail!("plugin health status line exceeds the size limit");
        }
        if byte[0] == b'\n' {
            break;
        }
    }

    let status_line = std::str::from_utf8(&status_line).context("plugin health status is not UTF-8")?;
    if status_line.starts_with("HTTP/1.1 200 ") || status_line.starts_with("HTTP/1.0 200 ") {
        Ok(())
    } else {
        bail!("plugin health endpoint did not return HTTP 200");
    }
}

async fn stop_child(child: &mut Child) {
    let _ = child.start_kill();
    let _ = timeout(Duration::from_secs(1), child.wait()).await;
}

fn unavailable(id: String, title: String, failure: PluginFailure) -> PluginInfo {
    PluginInfo {
        id,
        title,
        status: PluginStatus::Unavailable,
        ui_url: None,
        failure: Some(failure),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_identity_and_ui_paths() {
        let manifest = PluginManifest {
            id: "safe-plugin-1".to_owned(),
            title: "Safe plugin".to_owned(),
            executable: PathBuf::from("bin/plugin"),
            args: vec![],
            ui_path: "/panel/index.html".to_owned(),
        };
        assert!(validate_manifest(&manifest).is_ok());
        assert!(!valid_id("../plugin"));
        assert!(!valid_id("UpperCase"));
        assert!(!valid_ui_path("//evil.example/"));
        assert!(!valid_ui_path("/../outside"));
        assert!(!valid_ui_path("/panel?redirect=elsewhere"));
        assert!(valid_ui_path("/"));
    }
}
