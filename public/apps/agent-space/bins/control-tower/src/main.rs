use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use clap::{Parser, ValueEnum};
use control_tower_core::{DEFAULT_ROOST_MAX_HOPS, DEFAULT_ROOST_TOKEN_IDLE_TIMEOUT_SECS};
use control_tower_mcp::ControlTowerMcpServer;
use control_tower_plugin::ControlTowerPluginHost;
use control_tower_web::ControlTowerWeb;
use rmcp::ServiceExt;
use serde_json::json;

#[derive(Clone, Copy, Debug, Default, ValueEnum)]
enum RunMode {
    /// stdio MCP server plus the dashboard HTTP server in one process
    #[default]
    All,
    /// stdio MCP server only (no dashboard)
    Mcp,
}

#[derive(Debug, Parser)]
#[command(version, about = "Control tower: unified local MCP server and dashboard for agent-space")]
struct Args {
    #[arg(value_enum, default_value_t = RunMode::default())]
    mode: RunMode,
    #[arg(long, env = "CONTROL_TOWER_ROOST_STATE_PATH", default_value = ".roost/roost.sqlite3")]
    roost_state_path: PathBuf,
    #[arg(long, env = "CONTROL_TOWER_ROOST_ROLES_DIR", default_value = ".roost/roles")]
    roost_roles_dir: PathBuf,
    #[arg(
        long,
        env = "CONTROL_TOWER_MESSAGE_BOARD_STATE_PATH",
        default_value = ".roost/message-board.sqlite3"
    )]
    message_board_state_path: PathBuf,
    #[arg(long, env = "CONTROL_TOWER_MAX_HOPS", default_value_t = DEFAULT_ROOST_MAX_HOPS)]
    max_hops: u32,
    #[arg(
        long,
        env = "CONTROL_TOWER_TOKEN_IDLE_TIMEOUT_SECS",
        default_value_t = DEFAULT_ROOST_TOKEN_IDLE_TIMEOUT_SECS
    )]
    token_idle_timeout_secs: u64,
    #[arg(long, env = "CONTROL_TOWER_WEB_ADDR", default_value = "127.0.0.1:8787")]
    web_addr: String,
    #[arg(
        long = "server-info",
        env = "CONTROL_TOWER_SERVER_INFO",
        default_value = ".control-tower/server.json"
    )]
    server_info_path: PathBuf,
    /// JSON manifest containing explicitly enabled runtime plugins.
    #[arg(
        long,
        env = "CONTROL_TOWER_PLUGIN_MANIFEST",
        default_value = "examples/control-tower-plugins/plugins.json"
    )]
    plugin_manifest: PathBuf,
    /// The dashboard/notify API is unauthenticated; binding non-loopback is opt-in only.
    #[arg(long, env = "CONTROL_TOWER_ALLOW_REMOTE_WEB")]
    allow_remote_web: bool,
}

/// Removes `.control-tower/server.json` on every exit path, including early errors.
struct ServerInfoFile {
    path: PathBuf,
}

impl ServerInfoFile {
    fn write(path: &Path, url: &str, port: u16) -> Result<Self> {
        if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).with_context(|| format!("create server info directory {}", parent.display()))?;
        }
        let info = json!({ "pid": std::process::id(), "url": url, "port": port });
        std::fs::write(path, serde_json::to_vec_pretty(&info)?).with_context(|| format!("write {}", path.display()))?;
        Ok(Self { path: path.to_owned() })
    }
}

impl Drop for ServerInfoFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn plugin_environments(args: &Args) -> HashMap<String, Vec<(OsString, OsString)>> {
    let roost = vec![
        ("ROOST_STATE_PATH", args.roost_state_path.as_os_str().to_owned()),
        ("ROOST_ROLES_DIR", args.roost_roles_dir.as_os_str().to_owned()),
        ("ROOST_MAX_HOPS", OsString::from(args.max_hops.to_string())),
        (
            "ROOST_TOKEN_IDLE_TIMEOUT_SECS",
            OsString::from(args.token_idle_timeout_secs.to_string()),
        ),
    ];
    let message_board = vec![(
        "MESSAGE_BOARD_STATE_PATH",
        args.message_board_state_path.as_os_str().to_owned(),
    )];
    HashMap::from([
        (
            "roost".to_owned(),
            roost.into_iter().map(|(name, value)| (OsString::from(name), value)).collect(),
        ),
        (
            "message-board".to_owned(),
            message_board
                .into_iter()
                .map(|(name, value)| (OsString::from(name), value))
                .collect(),
        ),
    ])
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    let args = Args::parse();
    let plugins = ControlTowerPluginHost::load_with_env(Some(&args.plugin_manifest), &plugin_environments(&args))
        .await
        .context("load runtime plugins")?;
    let mcp = ControlTowerMcpServer::new(plugins.clone());

    let outcome = match args.mode {
        RunMode::Mcp => run_mcp(mcp).await,
        RunMode::All => run_all(&args, mcp, plugins.clone()).await,
    };
    plugins.shutdown().await;
    outcome
}

async fn run_mcp(mcp: ControlTowerMcpServer) -> Result<()> {
    let service = mcp
        .serve(rmcp::transport::stdio())
        .await
        .context("serve control tower MCP over stdio")?;
    service.waiting().await.context("wait for MCP client").map(|_| ())
}

async fn run_all(args: &Args, mcp: ControlTowerMcpServer, plugins: ControlTowerPluginHost) -> Result<()> {
    let web = ControlTowerWeb::new(plugins);
    let listener = tokio::net::TcpListener::bind(&args.web_addr)
        .await
        .with_context(|| format!("bind dashboard at {}", args.web_addr))?;
    let addr = listener.local_addr().context("read dashboard address")?;
    if !addr.ip().is_loopback() && !args.allow_remote_web {
        anyhow::bail!(
            "refusing to bind dashboard to non-loopback address {addr}: /api/plugins is unauthenticated; \
             pass --allow-remote-web (CONTROL_TOWER_ALLOW_REMOTE_WEB) to override"
        );
    }
    let url = format!("http://{addr}");
    let _server_info = ServerInfoFile::write(&args.server_info_path, &url, addr.port())?;
    eprintln!("control-tower dashboard on {url}");

    let mut web_task = tokio::spawn(async move { axum::serve(listener, web.router()).await });
    let service = mcp
        .serve(rmcp::transport::stdio())
        .await
        .context("serve control tower MCP over stdio")?;
    let outcome = tokio::select! {
        wait = service.waiting() => {
            web_task.abort();
            wait.context("wait for MCP client").map(|_| ())
        }
        joined = &mut web_task => match joined {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(anyhow::Error::new(error).context("serve dashboard")),
            Err(error) => Err(anyhow::Error::new(error).context("join dashboard task")),
        },
        signal = tokio::signal::ctrl_c() => {
            web_task.abort();
            signal.context("listen for ctrl-c").map(|_| ())
        }
    };
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_server_info_flag() {
        let args = Args::try_parse_from(["control-tower", "--server-info", "custom.json"]).unwrap();
        assert_eq!(args.server_info_path, PathBuf::from("custom.json"));
    }

    #[test]
    fn parses_plugin_manifest_flag() {
        let args = Args::try_parse_from(["control-tower", "--plugin-manifest", "plugins/local.json"]).unwrap();
        assert_eq!(args.plugin_manifest, PathBuf::from("plugins/local.json"));
    }

    #[test]
    fn forwards_state_paths_to_first_party_plugins() {
        let args = Args::try_parse_from([
            "control-tower",
            "--roost-state-path",
            "store/roost.sqlite3",
            "--message-board-state-path",
            "store/board.sqlite3",
        ])
        .unwrap();
        let environments = plugin_environments(&args);
        let roost = &environments["roost"];
        assert!(roost.contains(&(OsString::from("ROOST_STATE_PATH"), OsString::from("store/roost.sqlite3"))));
        assert!(environments["message-board"].contains(&(
            OsString::from("MESSAGE_BOARD_STATE_PATH"),
            OsString::from("store/board.sqlite3"),
        )));
    }
}
