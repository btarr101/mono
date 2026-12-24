//! Generic runtime plugin discovery and lifecycle for the Control Tower dashboard.

use std::{
    collections::{HashMap, HashSet},
    env,
    ffi::OsString,
    fs,
    io::{self, Read, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    process::{Child, Command},
    sync::Mutex,
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};
use uuid::Uuid;

const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_PLUGINS: usize = 32;
const MAX_READY_LINE_BYTES: usize = 128;
const STARTUP_TIMEOUT: Duration = Duration::from_secs(5);
const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);
const HEALTH_PROBE_TIMEOUT: Duration = Duration::from_millis(300);
const HTTP_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HTTP_REQUEST_BYTES: usize = 1024 * 1024;
const MAX_HTTP_RESPONSE_BYTES: usize = 1024 * 1024;
const MAX_HTTP_RESPONSE_HEADER_BYTES: usize = 16 * 1024;
const MAX_TOOLS_PER_PLUGIN: usize = 64;
const MAX_TOTAL_TOOLS: usize = 256;
const MAX_TOOL_NAME_BYTES: usize = 128;
const MAX_TOOL_DESCRIPTION_BYTES: usize = 4096;
const MAX_TOOL_SCHEMA_BYTES: usize = 64 * 1024;

/// An MCP tool descriptor served by a plugin at `GET /api/mcp/tools`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct McpToolDescriptor {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub input_schema: Value,
}

/// The `GET /api/mcp/tools` payload served by a plugin.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct McpToolCatalog {
    pub tools: Vec<McpToolDescriptor>,
}

/// An MCP tool discovered from a running plugin by the host.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PluginTool {
    pub plugin_id: String,
    pub name: String,
    pub description: Option<String>,
    pub input_schema: Value,
}

/// Returns the MCP tool namespace prefix for a plugin id.
///
/// Plugin ids use kebab-case; MCP tool names use underscores (`message-board` -> `message_board__`).
pub fn plugin_tool_namespace(plugin_id: &str) -> String {
    format!("{}__", plugin_id.replace('-', "_"))
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PluginInfo {
    pub id: String,
    pub title: String,
    pub status: PluginStatus,
    pub ui_url: Option<String>,
    pub operations: Vec<String>,
    pub failure: Option<PluginFailure>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginStatus {
    Available,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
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
struct PluginConfig {
    plugins: Vec<PluginManifest>,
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
    #[serde(default)]
    operations: Vec<String>,
    #[serde(default)]
    invoke: Vec<String>,
}

struct ManagedPlugin {
    info: PluginInfo,
    child: Option<Child>,
    port: Option<u16>,
}

#[derive(Clone)]
struct PluginAccess {
    token: String,
    invoke: HashSet<String>,
}

#[derive(Clone)]
struct PluginBridgeState {
    plugins: Arc<Mutex<Vec<ManagedPlugin>>>,
    access: Arc<HashMap<String, PluginAccess>>,
}

struct PluginBridgeServer {
    task: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for PluginBridgeServer {
    fn drop(&mut self) {
        if let Some(task) = self.task.get_mut().take() {
            task.abort();
        }
    }
}

/// Makes bounded JSON requests to a plugin over loopback HTTP.
///
/// Requests have a 10-second time limit, 1 MiB body limits, and a 16 KiB response-header limit.
#[derive(Clone, Copy, Debug)]
pub struct LoopbackJsonClient {
    address: SocketAddr,
}

impl LoopbackJsonClient {
    /// Creates a client for a loopback socket address.
    pub fn new(address: SocketAddr) -> Result<Self> {
        if !address.ip().is_loopback() || address.port() == 0 {
            bail!("plugin HTTP client requires a nonzero loopback address");
        }
        Ok(Self { address })
    }

    /// Creates a client for a plugin listening on the IPv4 loopback interface.
    pub fn from_port(port: u16) -> Result<Self> {
        Self::new(SocketAddr::from(([127, 0, 0, 1], port)))
    }

    /// Sends a GET request and deserializes its JSON response.
    pub async fn get_json<Response>(&self, path: &str) -> Result<Response>
    where
        Response: DeserializeOwned,
    {
        self.get_json_with_auth(path, None).await
    }

    async fn get_json_with_auth<Response>(&self, path: &str, auth: Option<(&str, &str)>) -> Result<Response>
    where
        Response: DeserializeOwned,
    {
        validate_absolute_path(path)?;
        let authorization =
            auth.map(|(plugin_id, token)| format!("X-Control-Tower-Plugin: {plugin_id}\r\nAuthorization: Bearer {token}\r\n"));
        timeout(HTTP_REQUEST_TIMEOUT, self.send_request("GET", path, None, authorization))
            .await
            .context("plugin HTTP request timed out")?
    }

    /// Sends a JSON POST request and deserializes its JSON response.
    pub async fn post_json<Request, Response>(&self, path: &str, request: &Request) -> Result<Response>
    where
        Request: Serialize + ?Sized,
        Response: DeserializeOwned,
    {
        self.post_json_with_timeout(path, request, Some(HTTP_REQUEST_TIMEOUT)).await
    }

    async fn post_json_with_auth<Request, Response>(&self, path: &str, request: &Request, auth: (&str, &str)) -> Result<Response>
    where
        Request: Serialize + ?Sized,
        Response: DeserializeOwned,
    {
        let authorization = format!("X-Control-Tower-Plugin: {}\r\nAuthorization: Bearer {}\r\n", auth.0, auth.1);
        self.post_json_with_authorization(path, request, Some(authorization), Some(HTTP_REQUEST_TIMEOUT))
            .await
    }

    async fn post_json_with_bearer<Request, Response>(&self, path: &str, request: &Request, token: &str) -> Result<Response>
    where
        Request: Serialize + ?Sized,
        Response: DeserializeOwned,
    {
        self.post_json_with_authorization(
            path,
            request,
            Some(format!("Authorization: Bearer {token}\r\n")),
            Some(HTTP_REQUEST_TIMEOUT),
        )
        .await
    }

    async fn post_json_with_authorization<Request, Response>(
        &self,
        path: &str,
        request: &Request,
        authorization: Option<String>,
        request_timeout: Option<Duration>,
    ) -> Result<Response>
    where
        Request: Serialize + ?Sized,
        Response: DeserializeOwned,
    {
        let request = async {
            validate_absolute_path(path)?;
            let mut body = BoundedJsonBody::default();
            serde_json::to_writer(&mut body, request).context("serialize HTTP JSON request")?;
            self.send_request("POST", path, Some(body.bytes), authorization).await
        };
        match request_timeout {
            Some(request_timeout) => timeout(request_timeout, request)
                .await
                .context("plugin HTTP request timed out")?,
            None => request.await,
        }
    }

    /// Sends a JSON POST request with an optional timeout.
    pub async fn post_json_with_timeout<Request, Response>(
        &self,
        path: &str,
        request: &Request,
        request_timeout: Option<Duration>,
    ) -> Result<Response>
    where
        Request: Serialize + ?Sized,
        Response: DeserializeOwned,
    {
        self.post_json_with_authorization(path, request, None, request_timeout).await
    }

    async fn send_request<Response>(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
        authorization: Option<String>,
    ) -> Result<Response>
    where
        Response: DeserializeOwned,
    {
        let body = body.unwrap_or_default();
        let host = self.address;
        let mut stream = TcpStream::connect(host)
            .await
            .with_context(|| format!("connect to plugin at {host}"))?;
        let request_head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\nAccept: application/json\r\nContent-Length: {}\r\n{}{}Connection: close\r\n\r\n",
            body.len(),
            if method == "POST" {
                "Content-Type: application/json\r\n"
            } else {
                ""
            },
            authorization.as_deref().unwrap_or_default(),
        );
        stream
            .write_all(request_head.as_bytes())
            .await
            .context("send plugin HTTP request headers")?;
        stream.write_all(&body).await.context("send plugin HTTP request body")?;

        let max_response_bytes = MAX_HTTP_RESPONSE_BYTES + MAX_HTTP_RESPONSE_HEADER_BYTES;
        let mut response = Vec::new();
        stream
            .take((max_response_bytes + 1) as u64)
            .read_to_end(&mut response)
            .await
            .context("read plugin HTTP response")?;
        if response.len() > max_response_bytes {
            bail!("plugin HTTP response exceeds the size limit");
        }

        let (status, response_body) = parse_http_response(&response)?;
        if status != 200 {
            bail!("plugin HTTP endpoint returned HTTP status {status}");
        }
        serde_json::from_slice(&response_body).context("parse plugin HTTP JSON response")
    }
}

/// Discovers and invokes runtime plugins through Control Tower's loopback bridge.
#[derive(Clone)]
pub struct ControlTowerPluginClient {
    plugin_id: String,
    token: String,
    bridge: LoopbackJsonClient,
}

impl ControlTowerPluginClient {
    /// Creates a plugin bridge client from its loopback bridge address and injected credentials.
    pub fn new(address: SocketAddr, plugin_id: impl Into<String>, token: impl Into<String>) -> Result<Self> {
        let plugin_id = plugin_id.into();
        let token = token.into();
        if !valid_id(&plugin_id) || token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
            bail!("invalid Control Tower plugin bridge credentials");
        }
        Ok(Self {
            plugin_id,
            token,
            bridge: LoopbackJsonClient::new(address)?,
        })
    }

    /// Reads bridge address and credentials injected by Control Tower at plugin startup.
    pub fn from_env() -> Result<Self> {
        let bridge_url = env::var("CONTROL_TOWER_PLUGIN_BRIDGE_URL").context("missing plugin bridge URL")?;
        let address = bridge_url
            .strip_prefix("http://")
            .context("plugin bridge URL must use http://")?
            .parse::<SocketAddr>()
            .context("plugin bridge URL must contain a loopback socket address")?;
        Self::new(
            address,
            env::var("CONTROL_TOWER_PLUGIN_ID").context("missing plugin bridge id")?,
            env::var("CONTROL_TOWER_PLUGIN_TOKEN").context("missing plugin bridge token")?,
        )
    }

    /// Lists runtime plugins and their declared operations.
    pub async fn list_plugins(&self) -> Result<Vec<PluginInfo>> {
        let response: PluginDiscoveryResponse = self
            .bridge
            .get_json_with_auth("/v1/plugins", Some((&self.plugin_id, &self.token)))
            .await?;
        Ok(response.plugins)
    }

    /// Invokes an operation declared by a permitted target plugin.
    pub async fn invoke<Request, Response>(&self, target: &str, operation: &str, input: &Request) -> Result<Response>
    where
        Request: Serialize + ?Sized,
        Response: DeserializeOwned,
    {
        let request = PluginInvokeRequest {
            target,
            operation,
            input,
        };
        let response: PluginInvokeResponse<Response> = self
            .bridge
            .post_json_with_auth("/v1/invoke", &request, (&self.plugin_id, &self.token))
            .await?;
        Ok(response.result)
    }
}

#[derive(Deserialize, Serialize)]
struct PluginDiscoveryResponse {
    plugins: Vec<PluginInfo>,
}

#[derive(Serialize)]
struct PluginInvokeRequest<'a, Input: ?Sized> {
    target: &'a str,
    operation: &'a str,
    input: &'a Input,
}

#[derive(Deserialize)]
struct PluginInvokeResponse<Response> {
    result: Response,
}

fn validate_absolute_path(path: &str) -> Result<()> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path
            .bytes()
            .any(|byte| !byte.is_ascii_graphic() || matches!(byte, b'?' | b'#' | b'\\'))
        || path.split('/').any(|segment| matches!(segment, "." | ".."))
    {
        bail!("plugin HTTP path must be a safe absolute path");
    }
    Ok(())
}

fn validate_tool_descriptor(namespace: &str, descriptor: &McpToolDescriptor) -> Result<()> {
    if descriptor.name.len() > MAX_TOOL_NAME_BYTES || !descriptor.name.starts_with(namespace) {
        bail!("tool name must start with {namespace} and be at most {MAX_TOOL_NAME_BYTES} bytes");
    }
    let suffix = &descriptor.name[namespace.len()..];
    if suffix.is_empty()
        || !suffix
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        bail!("tool name suffix must contain only lowercase ASCII letters, digits, or underscores");
    }
    if descriptor
        .description
        .as_ref()
        .is_some_and(|description| description.len() > MAX_TOOL_DESCRIPTION_BYTES)
    {
        bail!("tool description exceeds {MAX_TOOL_DESCRIPTION_BYTES} bytes");
    }
    if !descriptor.input_schema.is_object() {
        bail!("tool input schema must be a JSON object");
    }
    let schema_bytes = serde_json::to_vec(&descriptor.input_schema).context("encode tool input schema")?;
    if schema_bytes.len() > MAX_TOOL_SCHEMA_BYTES {
        bail!("tool input schema exceeds {MAX_TOOL_SCHEMA_BYTES} bytes");
    }
    Ok(())
}

/// Owns child processes for explicitly configured runtime plugins.
#[derive(Clone, Default)]
pub struct ControlTowerPluginHost {
    plugins: Arc<Mutex<Vec<ManagedPlugin>>>,
    bridge: Option<Arc<PluginBridgeServer>>,
}

impl ControlTowerPluginHost {
    pub fn empty() -> Self {
        Self::default()
    }

    /// Loads plugin definitions from a JSON manifest and starts each plugin.
    /// Individual plugin failures are kept as unavailable entries; an invalid manifest is fatal.
    pub async fn load(manifest: Option<&Path>) -> Result<Self> {
        Self::load_with_env(manifest, &HashMap::new()).await
    }

    /// Loads plugins with per-plugin environment overrides, keyed by plugin id.
    pub async fn load_with_env(
        manifest_path: Option<&Path>,
        environments: &HashMap<String, Vec<(OsString, OsString)>>,
    ) -> Result<Self> {
        let Some(manifest_path) = manifest_path else {
            return Ok(Self::empty());
        };

        let config = read_plugin_config(manifest_path)?;
        if config.plugins.len() > MAX_PLUGINS {
            bail!("plugin manifest exceeds the limit of {MAX_PLUGINS} plugins");
        }
        let ids = config.plugins.iter().map(|plugin| plugin.id.as_str()).collect::<HashSet<_>>();
        if ids.len() != config.plugins.len() {
            bail!("plugin manifest contains duplicate plugin ids");
        }
        let namespaces = config
            .plugins
            .iter()
            .map(|plugin| plugin_tool_namespace(&plugin.id))
            .collect::<HashSet<_>>();
        if namespaces.len() != config.plugins.len() {
            bail!("plugin manifest contains colliding MCP tool namespaces");
        }
        for plugin in &config.plugins {
            if plugin.invoke.iter().any(|target| !ids.contains(target.as_str())) {
                bail!("plugin {} grants invocation to an unknown plugin", plugin.id);
            }
        }

        let listener = TcpListener::bind("127.0.0.1:0").await.context("bind plugin bridge")?;
        let bridge_address = listener.local_addr().context("read plugin bridge address")?;
        let tokens = config
            .plugins
            .iter()
            .map(|plugin| (plugin.id.clone(), Uuid::new_v4().to_string()))
            .collect::<HashMap<_, _>>();
        let access = config
            .plugins
            .iter()
            .map(|plugin| {
                (
                    plugin.id.clone(),
                    PluginAccess {
                        token: tokens[&plugin.id].clone(),
                        invoke: plugin.invoke.iter().cloned().collect(),
                    },
                )
            })
            .collect::<HashMap<_, _>>();

        let plugins = join_all(config.plugins.into_iter().map(|plugin| {
            let mut environment = environments.get(&plugin.id).cloned().unwrap_or_default();
            environment.retain(|(name, _)| {
                !name.to_str().is_some_and(|name| {
                    name == "CONTROL_TOWER_PLUGIN_BRIDGE_URL"
                        || name == "CONTROL_TOWER_PLUGIN_ID"
                        || name == "CONTROL_TOWER_PLUGIN_TOKEN"
                })
            });
            environment.extend([
                (
                    OsString::from("CONTROL_TOWER_PLUGIN_BRIDGE_URL"),
                    OsString::from(format!("http://{bridge_address}")),
                ),
                (OsString::from("CONTROL_TOWER_PLUGIN_ID"), OsString::from(plugin.id.as_str())),
                (
                    OsString::from("CONTROL_TOWER_PLUGIN_TOKEN"),
                    OsString::from(tokens[&plugin.id].as_str()),
                ),
            ]);
            load_plugin(plugin, environment)
        }))
        .await;

        let plugins = Arc::new(Mutex::new(plugins));
        let bridge_state = PluginBridgeState {
            plugins: plugins.clone(),
            access: Arc::new(access),
        };
        let task = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, plugin_bridge_router(bridge_state)).await {
                eprintln!("control-tower plugin bridge stopped: {error}");
            }
        });
        Ok(Self {
            plugins,
            bridge: Some(Arc::new(PluginBridgeServer {
                task: Mutex::new(Some(task)),
            })),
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

    /// Discovers MCP tools advertised by available plugins through `GET /api/mcp/tools`.
    ///
    /// Unavailable plugins and plugins that do not serve a catalog contribute no tools. Descriptors
    /// with invalid names, schemas, or duplicate names are skipped.
    pub async fn list_tools(&self) -> Vec<PluginTool> {
        let _ = self.list().await;
        let plugins = {
            let plugins = self.plugins.lock().await;
            plugins
                .iter()
                .filter(|plugin| plugin.info.status == PluginStatus::Available)
                .filter_map(|plugin| plugin.port.map(|port| (plugin.info.id.clone(), port)))
                .collect::<Vec<_>>()
        };

        let catalogs = join_all(plugins.into_iter().map(|(plugin_id, port)| async move {
            let catalog = match LoopbackJsonClient::from_port(port) {
                Ok(client) => client.get_json::<McpToolCatalog>("/api/mcp/tools").await,
                Err(error) => Err(error),
            };
            (plugin_id, catalog)
        }))
        .await;

        let mut seen = HashSet::new();
        let mut tools = Vec::new();
        'plugins: for (plugin_id, catalog) in catalogs {
            let catalog = match catalog {
                Ok(catalog) => catalog,
                Err(error) => {
                    eprintln!("control-tower plugin {plugin_id} tool discovery failed: {error:#}");
                    continue;
                }
            };
            if catalog.tools.len() > MAX_TOOLS_PER_PLUGIN {
                eprintln!("control-tower plugin {plugin_id} advertised more than {MAX_TOOLS_PER_PLUGIN} tools");
                continue;
            }
            let namespace = plugin_tool_namespace(&plugin_id);
            for descriptor in catalog.tools {
                if let Err(error) = validate_tool_descriptor(&namespace, &descriptor) {
                    eprintln!("control-tower plugin {plugin_id} tool {} skipped: {error:#}", descriptor.name);
                    continue;
                }
                if tools.len() >= MAX_TOTAL_TOOLS {
                    eprintln!("control-tower MCP tool catalog reached the limit of {MAX_TOTAL_TOOLS} tools");
                    break 'plugins;
                }
                if !seen.insert(descriptor.name.clone()) {
                    eprintln!("control-tower plugin {plugin_id} tool {} skipped: duplicate tool name", descriptor.name);
                    continue;
                }
                tools.push(PluginTool {
                    plugin_id: plugin_id.clone(),
                    name: descriptor.name,
                    description: descriptor.description,
                    input_schema: descriptor.input_schema,
                });
            }
        }
        tools.sort_by(|left, right| left.name.cmp(&right.name));
        tools
    }

    /// Finds the loaded plugin that owns the namespace prefix of a tool name.
    pub async fn plugin_for_tool(&self, name: &str) -> Result<String> {
        let namespace = name
            .split_once("__")
            .map(|(namespace, _)| namespace)
            .with_context(|| format!("unknown tool {name}: expected <plugin>__<tool>"))?;
        let plugins = self.plugins.lock().await;
        let plugin = plugins
            .iter()
            .find(|plugin| plugin_tool_namespace(&plugin.info.id).strip_suffix("__") == Some(namespace))
            .with_context(|| format!("no plugin is registered for tool {name}"))?;
        Ok(plugin.info.id.clone())
    }

    /// Calls a named tool exposed by a running plugin using the default request timeout.
    pub async fn call_tool<Request: Serialize>(
        &self,
        plugin_id: &str,
        name: &str,
        arguments: &Request,
    ) -> Result<serde_json::Value> {
        self.call_tool_with_timeout(plugin_id, name, arguments, Some(HTTP_REQUEST_TIMEOUT))
            .await
    }

    /// Calls a named tool exposed by a running plugin with an optional request timeout.
    pub async fn call_tool_with_timeout<Request: Serialize>(
        &self,
        plugin_id: &str,
        name: &str,
        arguments: &Request,
        request_timeout: Option<Duration>,
    ) -> Result<serde_json::Value> {
        let port = {
            let mut plugins = self.plugins.lock().await;
            let plugin = plugins
                .iter_mut()
                .find(|plugin| plugin.info.id == plugin_id)
                .with_context(|| format!("plugin {plugin_id} is not loaded"))?;

            if plugin.info.status != PluginStatus::Available {
                bail!("plugin {plugin_id} is unavailable");
            }
            let port = plugin
                .port
                .with_context(|| format!("plugin {plugin_id} is stopped or unavailable"))?;
            let running = plugin.child.as_mut().is_some_and(|child| match child.try_wait() {
                Ok(None) => true,
                Ok(Some(_)) | Err(_) => false,
            });
            if !running {
                plugin.child = None;
                plugin.port = None;
                plugin.info.status = PluginStatus::Unavailable;
                plugin.info.ui_url = None;
                plugin.info.failure = Some(PluginFailure::ProcessExited);
                bail!("plugin {plugin_id} is stopped or unavailable");
            }
            port
        };

        let request = PluginToolRequest { name, arguments };
        let response: PluginToolResponse = LoopbackJsonClient::from_port(port)?
            .post_json_with_timeout("/api/mcp/call", &request, request_timeout)
            .await?;
        if let Some(error) = response.error {
            bail!("plugin tool call failed: {error}");
        }
        response.result.context("plugin tool response omitted its result")
    }

    /// Terminates the bridge and managed children, waiting briefly for each process to exit.
    pub async fn shutdown(&self) {
        if let Some(bridge) = &self.bridge
            && let Some(task) = bridge.task.lock().await.take()
        {
            task.abort();
        }
        let mut plugins = self.plugins.lock().await;
        for plugin in &mut *plugins {
            if let Some(mut child) = plugin.child.take()
                && child.try_wait().ok().flatten().is_none()
            {
                let _ = child.start_kill();
                let _ = timeout(Duration::from_secs(2), child.wait()).await;
            }
        }
    }
}

#[derive(Serialize)]
struct PluginOperationCall<'a> {
    operation: &'a str,
    input: &'a Value,
}

#[derive(Deserialize)]
struct PluginOperationResponse {
    result: Option<Value>,
    error: Option<String>,
}

#[derive(Serialize)]
struct PluginOperationResult {
    result: Value,
}

fn plugin_bridge_router(state: PluginBridgeState) -> Router {
    Router::new()
        .route("/v1/plugins", get(bridge_discover))
        .route("/v1/invoke", post(bridge_invoke))
        .layer(DefaultBodyLimit::max(MAX_HTTP_REQUEST_BYTES))
        .with_state(state)
}

async fn bridge_discover(
    State(state): State<PluginBridgeState>,
    headers: HeaderMap,
) -> Result<Json<PluginDiscoveryResponse>, (StatusCode, String)> {
    authenticate_plugin(&state, &headers)?;
    let host = ControlTowerPluginHost {
        plugins: state.plugins.clone(),
        bridge: None,
    };
    Ok(Json(PluginDiscoveryResponse {
        plugins: host.list().await,
    }))
}

async fn bridge_invoke(
    State(state): State<PluginBridgeState>,
    headers: HeaderMap,
    Json(request): Json<BridgeInvokeRequest>,
) -> Result<Json<PluginOperationResult>, (StatusCode, String)> {
    let caller = authenticate_plugin(&state, &headers)?;
    let access = &state.access[&caller];
    if !access.invoke.contains(&request.target) {
        return Err((
            StatusCode::FORBIDDEN,
            format!("plugin {caller} may not invoke {}", request.target),
        ));
    }

    let port = available_plugin_port(&state.plugins, &request.target).await?;
    {
        let plugins = state.plugins.lock().await;
        let target = plugins
            .iter()
            .find(|plugin| plugin.info.id == request.target)
            .ok_or_else(|| (StatusCode::NOT_FOUND, format!("plugin {} is not loaded", request.target)))?;
        if !target.info.operations.contains(&request.operation) {
            return Err((
                StatusCode::FORBIDDEN,
                format!("plugin {} does not expose operation {}", request.target, request.operation),
            ));
        }
    }

    let call = PluginOperationCall {
        operation: &request.operation,
        input: &request.input,
    };
    let target_token = state.access[&request.target].token.clone();
    let response: PluginOperationResponse = LoopbackJsonClient::from_port(port)
        .map_err(|error| (StatusCode::BAD_GATEWAY, error.to_string()))?
        .post_json_with_bearer("/api/plugin/invoke", &call, &target_token)
        .await
        .map_err(|error| (StatusCode::BAD_GATEWAY, error.to_string()))?;
    if let Some(error) = response.error {
        return Err((StatusCode::BAD_GATEWAY, error));
    }
    response
        .result
        .map(|result| Json(PluginOperationResult { result }))
        .ok_or_else(|| (StatusCode::BAD_GATEWAY, "plugin response omitted its result".to_owned()))
}

#[derive(Deserialize)]
struct BridgeInvokeRequest {
    target: String,
    operation: String,
    #[serde(default)]
    input: Value,
}

fn authenticate_plugin(state: &PluginBridgeState, headers: &HeaderMap) -> Result<String, (StatusCode, String)> {
    let plugin_id = headers
        .get("x-control-tower-plugin")
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| (StatusCode::UNAUTHORIZED, "missing plugin identity".to_owned()))?;
    let token = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or_else(|| (StatusCode::UNAUTHORIZED, "missing plugin bridge token".to_owned()))?;
    match state.access.get(plugin_id) {
        Some(access) if access.token == token => Ok(plugin_id.to_owned()),
        Some(_) | None => Err((StatusCode::UNAUTHORIZED, "invalid plugin bridge credentials".to_owned())),
    }
}

async fn available_plugin_port(plugins: &Arc<Mutex<Vec<ManagedPlugin>>>, plugin_id: &str) -> Result<u16, (StatusCode, String)> {
    let mut plugins = plugins.lock().await;
    let plugin = plugins
        .iter_mut()
        .find(|plugin| plugin.info.id == plugin_id)
        .ok_or_else(|| (StatusCode::NOT_FOUND, format!("plugin {plugin_id} is not loaded")))?;
    if plugin.info.status != PluginStatus::Available {
        return Err((StatusCode::SERVICE_UNAVAILABLE, format!("plugin {plugin_id} is unavailable")));
    }
    let port = plugin.port.ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            format!("plugin {plugin_id} is stopped or unavailable"),
        )
    })?;
    let running = plugin.child.as_mut().is_some_and(|child| match child.try_wait() {
        Ok(None) => true,
        Ok(Some(_)) | Err(_) => false,
    });
    if !running {
        plugin.child = None;
        plugin.port = None;
        plugin.info.status = PluginStatus::Unavailable;
        plugin.info.ui_url = None;
        plugin.info.failure = Some(PluginFailure::ProcessExited);
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            format!("plugin {plugin_id} is stopped or unavailable"),
        ));
    }
    Ok(port)
}

async fn load_plugin(manifest: PluginManifest, environment: Vec<(OsString, OsString)>) -> ManagedPlugin {
    let mut info = unavailable(manifest.id.clone(), manifest.title.clone(), PluginFailure::InvalidManifest);
    info.operations = manifest.operations.clone();
    if let Err(error) = validate_manifest(&manifest) {
        eprintln!("control-tower plugin {} unavailable: {error:#}", info.id);
        info.failure = Some(PluginFailure::InvalidManifest);
        return ManagedPlugin {
            info,
            child: None,
            port: None,
        };
    }

    let executable = match resolve_executable(&manifest.executable) {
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

    let mut command = Command::new(&executable);
    command
        .args(&manifest.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true);
    command.envs(environment);
    let mut child = match command.spawn() {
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

fn read_plugin_config(manifest_path: &Path) -> Result<PluginConfig> {
    let canonical =
        fs::canonicalize(manifest_path).with_context(|| format!("resolve plugin manifest {}", manifest_path.display()))?;
    let metadata = fs::metadata(&canonical).with_context(|| format!("inspect plugin manifest {}", canonical.display()))?;
    if !metadata.is_file() || metadata.len() > MAX_MANIFEST_BYTES {
        bail!("plugin manifest is not a regular file or exceeds the size limit");
    }

    let mut contents = Vec::with_capacity(metadata.len() as usize);
    fs::File::open(&canonical)
        .with_context(|| format!("open plugin manifest {}", canonical.display()))?
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut contents)
        .with_context(|| format!("read plugin manifest {}", canonical.display()))?;
    if contents.len() as u64 > MAX_MANIFEST_BYTES {
        bail!("plugin manifest exceeds the size limit");
    }
    let mut config: PluginConfig = serde_json::from_slice(&contents).context("parse plugin manifest JSON")?;
    if let Some(manifest_dir) = canonical.parent() {
        for plugin in &mut config.plugins {
            if plugin.executable.is_relative() {
                plugin.executable = manifest_dir.join(&plugin.executable);
            }
        }
    }
    Ok(config)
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
    if manifest.operations.len() > 128
        || manifest.operations.iter().any(|operation| !valid_operation(operation))
        || manifest.operations.iter().collect::<HashSet<_>>().len() != manifest.operations.len()
    {
        bail!("plugin operations must be unique valid names");
    }
    if manifest.invoke.len() > MAX_PLUGINS
        || manifest.invoke.iter().any(|plugin_id| !valid_id(plugin_id))
        || manifest.invoke.iter().collect::<HashSet<_>>().len() != manifest.invoke.len()
    {
        bail!("plugin invocation permissions must be unique valid plugin ids");
    }
    if !valid_ui_path(&manifest.ui_path) {
        bail!("plugin ui_path must be a safe absolute path without query, fragment, or parent segments");
    }
    Ok(())
}

fn valid_operation(operation: &str) -> bool {
    !operation.is_empty()
        && operation.len() <= 64
        && operation.as_bytes()[0].is_ascii_alphanumeric()
        && operation
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_')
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

fn resolve_executable(executable: &Path) -> Result<PathBuf> {
    if executable.as_os_str().is_empty() {
        bail!("executable path must not be empty");
    }
    let canonical = fs::canonicalize(executable).context("resolve plugin executable")?;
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
        if let Ok(Ok(())) = timeout(HEALTH_PROBE_TIMEOUT, health_probe(port)).await {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        sleep(Duration::from_millis(50)).await;
    }
}

#[derive(Default)]
struct BoundedJsonBody {
    bytes: Vec<u8>,
}

impl Write for BoundedJsonBody {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.bytes.len().saturating_add(bytes.len()) > MAX_HTTP_REQUEST_BYTES {
            return Err(io::Error::other("HTTP JSON request exceeds the size limit"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Serialize)]
struct PluginToolRequest<'a, Arguments> {
    name: &'a str,
    arguments: &'a Arguments,
}

#[derive(Deserialize)]
struct PluginToolResponse {
    result: Option<serde_json::Value>,
    error: Option<String>,
}

fn parse_http_response(response: &[u8]) -> Result<(u16, Vec<u8>)> {
    let header_end = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .context("plugin returned an incomplete HTTP response header")?;
    if header_end > MAX_HTTP_RESPONSE_HEADER_BYTES {
        bail!("plugin HTTP response headers exceed the size limit");
    }

    let headers = std::str::from_utf8(&response[..header_end]).context("plugin returned invalid HTTP headers")?;
    let mut lines = headers.split("\r\n");
    let status_line = lines.next().context("plugin returned an empty HTTP response")?;
    let mut status_fields = status_line.split_ascii_whitespace();
    let version = status_fields.next().unwrap_or_default();
    if version != "HTTP/1.0" && version != "HTTP/1.1" {
        bail!("plugin returned an invalid HTTP status line");
    }
    let status = status_fields
        .next()
        .context("plugin returned an invalid HTTP status line")?
        .parse::<u16>()
        .context("plugin returned an invalid HTTP status code")?;

    let mut content_length = None;
    let mut chunked = false;
    for line in lines {
        let (name, value) = line.split_once(':').context("plugin returned a malformed HTTP header")?;
        if name.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                bail!("plugin returned duplicate Content-Length headers");
            }
            content_length = Some(
                value
                    .trim()
                    .parse::<usize>()
                    .context("plugin returned an invalid Content-Length")?,
            );
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            if chunked || !value.trim().eq_ignore_ascii_case("chunked") {
                bail!("plugin returned an unsupported Transfer-Encoding");
            }
            chunked = true;
        }
    }
    if chunked && content_length.is_some() {
        bail!("plugin response has both Transfer-Encoding and Content-Length");
    }

    let wire_body = &response[header_end + 4..];
    let body = if chunked {
        decode_chunked_body(wire_body)?
    } else if let Some(length) = content_length {
        if length > MAX_HTTP_RESPONSE_BYTES {
            bail!("plugin HTTP response body exceeds the size limit");
        }
        if wire_body.len() != length {
            bail!("plugin HTTP response body length does not match Content-Length");
        }
        wire_body.to_vec()
    } else {
        if wire_body.len() > MAX_HTTP_RESPONSE_BYTES {
            bail!("plugin HTTP response body exceeds the size limit");
        }
        wire_body.to_vec()
    };

    Ok((status, body))
}

fn decode_chunked_body(mut wire_body: &[u8]) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let line_end = wire_body
            .windows(2)
            .position(|window| window == b"\r\n")
            .context("plugin returned an incomplete chunked response")?;
        let size_line = std::str::from_utf8(&wire_body[..line_end]).context("plugin returned an invalid chunk size")?;
        let size = usize::from_str_radix(size_line.split(';').next().unwrap_or_default().trim(), 16)
            .context("plugin returned an invalid chunk size")?;
        wire_body = &wire_body[line_end + 2..];

        if size == 0 {
            loop {
                let trailer_end = wire_body
                    .windows(2)
                    .position(|window| window == b"\r\n")
                    .context("plugin returned incomplete chunk trailers")?;
                if trailer_end == 0 {
                    wire_body = &wire_body[2..];
                    if wire_body.is_empty() {
                        return Ok(body);
                    }
                    bail!("plugin returned data after the chunked response");
                }
                wire_body = &wire_body[trailer_end + 2..];
            }
        }

        if body
            .len()
            .checked_add(size)
            .is_none_or(|length| length > MAX_HTTP_RESPONSE_BYTES)
        {
            bail!("plugin HTTP response body exceeds the size limit");
        }
        if wire_body.len() < size + 2 || &wire_body[size..size + 2] != b"\r\n" {
            bail!("plugin returned an incomplete chunked response");
        }
        body.extend_from_slice(&wire_body[..size]);
        wire_body = &wire_body[size + 2..];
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
        operations: Vec::new(),
        failure: Some(failure),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn calls_tool_and_decodes_chunked_axum_response() {
        let result_body = br#"{"result":{"ok":true}}"#;
        let (port, request) = mock_tool_endpoint(chunked_http_response(result_body)).await;

        let client = LoopbackJsonClient::from_port(port).unwrap();
        let result: serde_json::Value = client
            .post_json(
                "/api/mcp/call",
                &serde_json::json!({"name": "echo", "arguments": {"value": 7}}),
            )
            .await
            .unwrap();
        let request = request.await.unwrap();
        let request_text = std::str::from_utf8(&request).unwrap();
        let (headers, body) = request_text.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("POST /api/mcp/call HTTP/1.1\r\n"));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(body).unwrap(),
            serde_json::json!({"name": "echo", "arguments": {"value": 7}})
        );
        assert_eq!(result["result"], serde_json::json!({"ok": true}));

        let body = br#"{"result":"length-delimited"}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            std::str::from_utf8(body).unwrap()
        );
        let (port, _) = mock_tool_endpoint(response.into_bytes()).await;
        let response: serde_json::Value = LoopbackJsonClient::from_port(port)
            .unwrap()
            .post_json("/api/mcp/call", &serde_json::json!({"name": "echo", "arguments": null}))
            .await
            .unwrap();
        assert_eq!(response["result"], serde_json::json!("length-delimited"));
    }

    #[tokio::test]
    async fn supports_plugin_calls_longer_than_ten_seconds() {
        let (port, request) = mock_tool_endpoint_after(
            b"HTTP/1.1 200 OK\r\nContent-Length: 19\r\nConnection: close\r\n\r\n{\"result\":\"waited\"}".to_vec(),
            Duration::from_millis(10_100),
        )
        .await;
        let response: serde_json::Value = LoopbackJsonClient::from_port(port)
            .unwrap()
            .post_json_with_timeout("/api/mcp/call", &serde_json::json!({}), Some(Duration::from_secs(12)))
            .await
            .unwrap();
        assert_eq!(response["result"], "waited");
        request.await.unwrap();
    }

    #[tokio::test]
    async fn supports_get_json_and_rejects_unsafe_paths() {
        let (port, request) =
            mock_tool_endpoint(b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: close\r\n\r\n{\"healthy\":true}".to_vec())
                .await;
        let client = LoopbackJsonClient::from_port(port).unwrap();
        let response: serde_json::Value = client.get_json("/healthz").await.unwrap();
        assert_eq!(response, serde_json::json!({"healthy": true}));
        let request = request.await.unwrap();
        assert!(
            std::str::from_utf8(&request)
                .unwrap()
                .starts_with("GET /healthz HTTP/1.1\r\n")
        );

        for path in ["healthz", "//example.test/", "/../private", "/healthz?full=1", "/healthz\\x"] {
            assert!(
                client.get_json::<serde_json::Value>(path).await.is_err(),
                "accepted path {path}"
            );
        }
        assert!(LoopbackJsonClient::new("0.0.0.0:8000".parse().unwrap()).is_err());
    }

    #[tokio::test]
    async fn bounds_serialized_tool_request_before_sending() {
        #[derive(Serialize)]
        struct LargeToolArguments {
            body: String,
        }

        let client = LoopbackJsonClient::from_port(1).unwrap();
        let arguments = LargeToolArguments {
            body: "x".repeat(MAX_HTTP_REQUEST_BYTES),
        };
        let request = PluginToolRequest {
            name: "echo",
            arguments: &arguments,
        };
        let error = client
            .post_json::<_, serde_json::Value>("/api/mcp/call", &request)
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("HTTP JSON request exceeds the size limit"));
    }

    #[tokio::test]
    async fn reports_bad_http_status_and_json_responses() {
        let (port, _) =
            mock_tool_endpoint(b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()).await;
        let error = LoopbackJsonClient::from_port(port)
            .unwrap()
            .post_json::<_, serde_json::Value>("/api/mcp/call", &serde_json::json!({}))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("HTTP status 503"));

        let (port, _) =
            mock_tool_endpoint(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nnot-json".to_vec()).await;
        let error = LoopbackJsonClient::from_port(port)
            .unwrap()
            .post_json::<_, serde_json::Value>("/api/mcp/call", &serde_json::json!({}))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("plugin HTTP JSON response"));
    }

    #[tokio::test]
    async fn rejects_malformed_http_and_oversized_requests() {
        let (port, _) = mock_tool_endpoint(b"not an HTTP response".to_vec()).await;
        let error = LoopbackJsonClient::from_port(port)
            .unwrap()
            .post_json::<_, serde_json::Value>("/api/mcp/call", &serde_json::json!({}))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("HTTP response header"));

        let error = LoopbackJsonClient::from_port(1)
            .unwrap()
            .post_json::<_, serde_json::Value>("/", &serde_json::json!({"payload": "x".repeat(MAX_HTTP_REQUEST_BYTES)}))
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("request exceeds the size limit"));

        let oversized_length = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", MAX_HTTP_RESPONSE_BYTES + 1);
        let error = parse_http_response(oversized_length.as_bytes()).unwrap_err();
        assert!(error.to_string().contains("response body exceeds the size limit"));
    }

    #[tokio::test]
    async fn rejects_missing_stopped_and_unavailable_plugins() {
        let host = ControlTowerPluginHost::empty();
        let missing = host.call_tool("missing", "echo", &serde_json::Value::Null).await.unwrap_err();
        assert!(missing.to_string().contains("not loaded"));

        let stopped_host = host_with_plugin(PluginStatus::Available, None, Some(12345));
        let stopped = stopped_host
            .call_tool("fixture", "echo", &serde_json::Value::Null)
            .await
            .unwrap_err();
        assert!(stopped.to_string().contains("stopped or unavailable"));

        let unavailable_host = host_with_plugin(PluginStatus::Unavailable, None, None);
        let unavailable = unavailable_host
            .call_tool("fixture", "echo", &serde_json::Value::Null)
            .await
            .unwrap_err();
        assert!(unavailable.to_string().contains("unavailable"));
    }

    async fn mock_tool_endpoint(response: Vec<u8>) -> (u16, tokio::task::JoinHandle<Vec<u8>>) {
        mock_tool_endpoint_after(response, Duration::ZERO).await
    }

    async fn mock_tool_endpoint_after(response: Vec<u8>, delay: Duration) -> (u16, tokio::task::JoinHandle<Vec<u8>>) {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0_u8; 1024];
            let request_end = loop {
                let read = stream.read(&mut buffer).await.unwrap();
                assert_ne!(read, 0);
                request.extend_from_slice(&buffer[..read]);
                if let Some(header_end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
                    let headers = std::str::from_utf8(&request[..header_end]).unwrap();
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            line.split_once(':')
                                .filter(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                                .map(|(_, value)| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    let request_end = header_end + 4 + content_length;
                    if request.len() >= request_end {
                        break request_end;
                    }
                }
            };
            request.truncate(request_end);
            tokio::time::sleep(delay).await;
            stream.write_all(&response).await.unwrap();
            request
        });
        (port, task)
    }

    fn chunked_http_response(body: &[u8]) -> Vec<u8> {
        let mut response = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".to_vec();
        for chunk in body.chunks(5) {
            response.extend_from_slice(format!("{:X}\r\n", chunk.len()).as_bytes());
            response.extend_from_slice(chunk);
            response.extend_from_slice(b"\r\n");
        }
        response.extend_from_slice(b"0\r\n\r\n");
        response
    }

    fn host_with_plugin(status: PluginStatus, child: Option<Child>, port: Option<u16>) -> ControlTowerPluginHost {
        ControlTowerPluginHost {
            plugins: Arc::new(Mutex::new(vec![ManagedPlugin {
                info: PluginInfo {
                    id: "fixture".to_owned(),
                    title: "Fixture".to_owned(),
                    status,
                    ui_url: None,
                    operations: vec!["echo".to_owned()],
                    failure: None,
                },
                child,
                port,
            }])),
            bridge: None,
        }
    }

    #[test]
    fn validates_tool_descriptors_and_namespaces() {
        let namespace = plugin_tool_namespace("message-board");
        assert_eq!(namespace, "message_board__");
        let valid = McpToolDescriptor {
            name: "message_board__create_post".to_owned(),
            description: Some("Create a post".to_owned()),
            input_schema: serde_json::json!({ "type": "object" }),
        };
        assert!(validate_tool_descriptor(&namespace, &valid).is_ok());

        let unprefixed = McpToolDescriptor {
            name: "create_post".to_owned(),
            ..valid.clone()
        };
        assert!(validate_tool_descriptor(&namespace, &unprefixed).is_err());

        let bad_characters = McpToolDescriptor {
            name: "message_board__create-post".to_owned(),
            ..valid.clone()
        };
        assert!(validate_tool_descriptor(&namespace, &bad_characters).is_err());

        let non_object_schema = McpToolDescriptor {
            input_schema: serde_json::json!([]),
            ..valid
        };
        assert!(validate_tool_descriptor(&namespace, &non_object_schema).is_err());
    }

    #[test]
    fn validates_identity_and_ui_paths() {
        let manifest = PluginManifest {
            id: "safe-plugin-1".to_owned(),
            title: "Safe plugin".to_owned(),
            executable: PathBuf::from("bin/plugin"),
            args: vec![],
            ui_path: "/panel/index.html".to_owned(),
            operations: vec!["echo".to_owned()],
            invoke: vec![],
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
