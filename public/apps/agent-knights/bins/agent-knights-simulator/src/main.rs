use std::path::PathBuf;

use agent_knights_core::TokenConfig;
use agent_knights_mcp::{AgentKnightsMcpServer, ResultFormat, set_result_format};
use agent_knights_mtg::sync_oracle_cards;
use agent_knights_simulator::{
    DEFAULT_ACTION_TIMEOUT_SECONDS, DEFAULT_DECK_IMPORTER_USER_AGENT, DEFAULT_MAX_TURNS, DEFAULT_MESSAGE_TIMEOUT_SECONDS,
    Simulator, SimulatorConfig, StoreConfig,
};
use agent_knights_web::AgentKnightsWeb;
use anyhow::{Context, Result};
use axum::Router;
use chrono::Duration;
use clap::{Parser, ValueEnum};
use rmcp::{ServiceExt, transport::streamable_http_server::StreamableHttpServerConfig};

const DEFAULT_TOKEN_TTL_SECONDS: i64 = 86_400;

#[derive(Clone, Copy, Debug, Default, ValueEnum)]
enum RunMode {
    #[default]
    Server,
    Web,
    /// MCP over stdio + web adapter over HTTP, sharing one in-process GameService/ThoughtService.
    All,
    SyncCards,
}

#[derive(Clone, Copy, Debug, Default, ValueEnum)]
enum ResultFormatArg {
    #[default]
    Toon,
    Json,
}

#[derive(Debug, Parser)]
#[command(version, about = "Agent Knights local simulator, MCP stdio server, and web adapter")]
struct Args {
    #[arg(value_enum, default_value_t = RunMode::default())]
    mode: RunMode,
    #[arg(long, env = "AGENT_KNIGHTS_SIGNING_SECRET")]
    signing_secret: Option<String>,
    #[arg(long, env = "AGENT_KNIGHTS_TOKEN_ISSUER", default_value = "agent-knights")]
    token_issuer: String,
    #[arg(long, env = "AGENT_KNIGHTS_TOKEN_TTL_SECONDS", default_value_t = DEFAULT_TOKEN_TTL_SECONDS)]
    token_ttl_seconds: i64,
    #[arg(long, env = "AGENT_KNIGHTS_STORE_PATH")]
    store_path: Option<PathBuf>,
    #[arg(long, env = "AGENT_KNIGHTS_DATABASE_URL")]
    database_url: Option<String>,
    #[arg(long, env = "AGENT_KNIGHTS_CARDS_PATH", default_value = "data/cards.json")]
    cards_path: PathBuf,
    #[arg(long, env = "AGENT_KNIGHTS_DEFAULT_MAX_TURNS", default_value_t = DEFAULT_MAX_TURNS)]
    default_max_turns: u32,
    #[arg(
        long,
        env = "AGENT_KNIGHTS_MESSAGE_TIMEOUT_MS",
        default_value_t = (DEFAULT_MESSAGE_TIMEOUT_SECONDS * 1000) as u64
    )]
    message_timeout_ms: u64,
    #[arg(
        long,
        env = "AGENT_KNIGHTS_ACTION_TIMEOUT_MS",
        default_value_t = (DEFAULT_ACTION_TIMEOUT_SECONDS * 1000) as u64
    )]
    action_timeout_ms: u64,
    #[arg(long, env = "AGENT_KNIGHTS_USER_AGENT", default_value = DEFAULT_DECK_IMPORTER_USER_AGENT)]
    user_agent: String,
    #[arg(long, env = "AGENT_KNIGHTS_WEB_ADDR", default_value = "127.0.0.1:8787")]
    web_addr: String,
    #[arg(
        long,
        env = "AGENT_KNIGHTS_MCP_ALLOWED_HOSTS",
        value_delimiter = ',',
        default_value = "localhost,127.0.0.1,::1,agentknights.btarr.xyz"
    )]
    mcp_allowed_hosts: Vec<String>,
    /// Shared bearer token required by admin MCP tools (create_game, get_create_status, resume_game, get_resume_status).
    #[arg(long, env = "AGENT_KNIGHTS_MCP_API_KEY")]
    mcp_api_key: Option<String>,
    /// Tool result encoding: `toon` for LLM agents, `json` for scripted clients.
    #[arg(long, env = "AGENT_KNIGHTS_RESULT_FORMAT", value_enum, default_value_t = ResultFormatArg::default())]
    result_format: ResultFormatArg,
}

fn require_mcp_api_key(args: &Args) -> Result<&str> {
    args.mcp_api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .ok_or_else(|| anyhow::anyhow!("AGENT_KNIGHTS_MCP_API_KEY is required for HTTP MCP (web/all modes)"))
}

fn http_router(web: &AgentKnightsWeb, mcp: &AgentKnightsMcpServer, args: &Args) -> Router {
    let mcp_service =
        mcp.streamable_http(StreamableHttpServerConfig::default().with_allowed_hosts(args.mcp_allowed_hosts.clone()));
    web.router().merge(Router::new().route_service("/mcp", mcp_service))
}

fn simulator_config(args: &Args) -> Result<SimulatorConfig> {
    let token_config = match &args.signing_secret {
        Some(secret) => TokenConfig::new(
            args.token_issuer.clone(),
            secret.clone().into_bytes(),
            Duration::seconds(args.token_ttl_seconds),
        ),
        None => {
            if args.database_url.is_some() || args.store_path.is_some() {
                anyhow::bail!(
                    "AGENT_KNIGHTS_SIGNING_SECRET is required when persistent storage is configured \
                     (AGENT_KNIGHTS_DATABASE_URL or AGENT_KNIGHTS_STORE_PATH)"
                );
            }
            eprintln!("warning: AGENT_KNIGHTS_SIGNING_SECRET is unset; using an ephemeral signing secret");
            TokenConfig::ephemeral()
                .with_issuer(args.token_issuer.clone())
                .with_ttl(Duration::seconds(args.token_ttl_seconds))
        }
    };
    let store = match (&args.database_url, &args.store_path) {
        (Some(database_url), _) => StoreConfig::Postgres(database_url.clone()),
        (None, Some(path)) => StoreConfig::Sqlite(path.clone()),
        (None, None) => StoreConfig::Memory,
    };
    let message_timeout =
        Duration::milliseconds(i64::try_from(args.message_timeout_ms).context("AGENT_KNIGHTS_MESSAGE_TIMEOUT_MS is too large")?);
    let action_timeout =
        Duration::milliseconds(i64::try_from(args.action_timeout_ms).context("AGENT_KNIGHTS_ACTION_TIMEOUT_MS is too large")?);

    Ok(SimulatorConfig::new(&args.cards_path)
        .with_token_config(token_config)
        .with_store(store)
        .with_default_max_turns(args.default_max_turns)
        .with_default_message_timeout(message_timeout)
        .with_default_action_timeout(action_timeout)
        .with_deck_importer_user_agent(&args.user_agent))
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    let _ = dotenvy::dotenv();
    let args = Args::parse();
    match args.mode {
        RunMode::Server => {
            set_result_format(match args.result_format {
                ResultFormatArg::Toon => ResultFormat::Toon,
                ResultFormatArg::Json => ResultFormat::Json,
            });
            let config = simulator_config(&args)?;
            let simulator = Simulator::from_config(config).await.context("start simulator")?;
            let server = AgentKnightsMcpServer::new(simulator.game_service().clone(), simulator.thought_service().clone());
            let service = server.serve(rmcp::transport::stdio()).await.context("serve MCP over stdio")?;
            let wait_result = service.waiting().await;
            simulator.shutdown();
            wait_result.context("wait for MCP client")?;
            Ok(())
        }
        RunMode::Web => {
            let config = simulator_config(&args)?;
            let simulator = Simulator::from_config(config).await.context("start simulator")?;
            let games = simulator.game_service().clone();
            let thoughts = simulator.thought_service().clone();
            let web = AgentKnightsWeb::new(games.clone(), thoughts.clone());
            let api_key = require_mcp_api_key(&args)?;
            let mcp = AgentKnightsMcpServer::new(games, thoughts).with_admin_api_key(api_key);
            let router = http_router(&web, &mcp, &args);
            let listener = tokio::net::TcpListener::bind(&args.web_addr)
                .await
                .with_context(|| format!("bind web adapter at {}", args.web_addr))?;
            eprintln!(
                "agent-knights web listening on http://{} (MCP at http://{}/mcp)",
                args.web_addr, args.web_addr
            );
            let result = axum::serve(listener, router).await.context("serve web adapter");
            simulator.shutdown();
            result
        }
        RunMode::All => {
            let config = simulator_config(&args)?;
            let simulator = Simulator::from_config(config).await.context("start simulator")?;
            let games = simulator.game_service().clone();
            let thoughts = simulator.thought_service().clone();
            let web = AgentKnightsWeb::new(games.clone(), thoughts.clone());
            let api_key = require_mcp_api_key(&args)?;
            let mcp = AgentKnightsMcpServer::new(games, thoughts).with_admin_api_key(api_key);
            let router = http_router(&web, &mcp, &args);
            let listener = tokio::net::TcpListener::bind(&args.web_addr)
                .await
                .with_context(|| format!("bind web adapter at {}", args.web_addr))?;
            eprintln!(
                "agent-knights combined service: MCP on stdio and http://{}/mcp, web on http://{}",
                args.web_addr, args.web_addr
            );
            let mut web_task = tokio::spawn(async move { axum::serve(listener, router).await });
            let service = mcp.serve(rmcp::transport::stdio()).await.context("serve MCP over stdio")?;
            let outcome = tokio::select! {
                wait = service.waiting() => {
                    web_task.abort();
                    wait.context("wait for MCP client").map(|_| ())
                }
                joined = &mut web_task => match joined {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(error)) => Err(anyhow::Error::new(error).context("serve web adapter")),
                    Err(error) => Err(anyhow::Error::new(error).context("join web adapter task")),
                },
            };
            simulator.shutdown();
            outcome
        }
        RunMode::SyncCards => {
            let report = sync_oracle_cards(&args.cards_path, &args.user_agent)
                .await
                .context("sync Scryfall oracle cards")?;
            println!(
                "Wrote {} cards to {} (Scryfall bulk updated {})",
                report.count,
                report.output.display(),
                report.updated_at.as_deref().unwrap_or("unknown")
            );
            Ok(())
        }
    }
}
