use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, ValueEnum};
use control_tower_core::{ControlTowerConfig, DEFAULT_ROOST_MAX_HOPS};
use control_tower_mcp::ControlTowerMcpServer;
use control_tower_roost::build_roost_broker;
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
    #[arg(long, env = "CONTROL_TOWER_MAX_HOPS", default_value_t = DEFAULT_ROOST_MAX_HOPS)]
    max_hops: u32,
    #[arg(long, env = "CONTROL_TOWER_WEB_ADDR", default_value = "127.0.0.1:0")]
    web_addr: String,
    #[arg(long, env = "CONTROL_TOWER_SERVER_INFO", default_value = ".control-tower/server.json")]
    server_info_path: PathBuf,
}

fn write_server_info(path: &Path, url: &str, port: u16) -> Result<()> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).with_context(|| format!("create server info directory {}", parent.display()))?;
    }
    let info = json!({ "pid": std::process::id(), "url": url, "port": port });
    std::fs::write(path, serde_json::to_vec_pretty(&info)?).with_context(|| format!("write {}", path.display()))
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    let args = Args::parse();
    let config = ControlTowerConfig {
        roost_state_path: args.roost_state_path.clone(),
        roost_roles_dir: args.roost_roles_dir.clone(),
        max_hops: args.max_hops,
        web_addr: args.web_addr.clone(),
        server_info_path: args.server_info_path.clone(),
    };

    let broker = build_roost_broker(&config).context("build roost component")?;
    let mcp = ControlTowerMcpServer::new(broker.clone());

    match args.mode {
        RunMode::Mcp => {
            let service = mcp
                .serve(rmcp::transport::stdio())
                .await
                .context("serve control tower MCP over stdio")?;
            service.waiting().await.context("wait for MCP client")?;
            Ok(())
        }
        RunMode::All => {
            let web = ControlTowerWeb::new(broker);
            let listener = tokio::net::TcpListener::bind(&args.web_addr)
                .await
                .with_context(|| format!("bind dashboard at {}", args.web_addr))?;
            let addr = listener.local_addr().context("read dashboard address")?;
            let url = format!("http://{addr}");
            write_server_info(&args.server_info_path, &url, addr.port())?;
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
            };
            let _ = std::fs::remove_file(&args.server_info_path);
            outcome
        }
    }
}
