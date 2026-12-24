use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use rmcp::ServiceExt;
use roost_broker::RoostBroker;
use roost_core::RoostConfig;
use roost_mcp::RoostMcpServer;
use roost_store::SqliteStore;

#[derive(Debug, Parser)]
#[command(version, about = "Roost stdio MCP server: roles, mail, and blocking wake")]
struct Args {
    #[arg(long, env = "ROOST_STATE_PATH", default_value = ".roost/roost.sqlite3")]
    state_path: PathBuf,
    #[arg(long, env = "ROOST_ROLES_DIR", default_value = ".roost/roles")]
    roles_dir: PathBuf,
    #[arg(long, env = "ROOST_MAX_HOPS", default_value_t = roost_core::DEFAULT_MAX_HOPS)]
    max_hops: u32,
    #[arg(
        long,
        env = "ROOST_TOKEN_IDLE_TIMEOUT_SECS",
        default_value_t = roost_core::DEFAULT_TOKEN_IDLE_TIMEOUT_SECS
    )]
    token_idle_timeout_secs: u64,
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    let args = Args::parse();
    if let Some(parent) = args.state_path.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("create state directory {}", parent.display()))?;
    }

    let store =
        SqliteStore::open(&args.state_path).with_context(|| format!("open roost store at {}", args.state_path.display()))?;
    let config = RoostConfig {
        roles_dir: args.roles_dir,
        max_hops: args.max_hops,
        token_idle_timeout_secs: args.token_idle_timeout_secs,
    };
    let server = RoostMcpServer::new(RoostBroker::new(store, config));

    let service = server
        .serve(rmcp::transport::stdio())
        .await
        .context("serve roost MCP over stdio")?;
    service.waiting().await.context("wait for MCP client")?;
    Ok(())
}
