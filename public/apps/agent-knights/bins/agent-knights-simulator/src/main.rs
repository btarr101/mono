use std::{path::PathBuf, sync::Arc, time::Duration as StdDuration};

use agent_knights_agent_tools::AgentTools;
use agent_knights_agents::{AgentSessionConfig, HarnessManager, OpenAiCompatibleConfig, OpenAiCompatibleModel};
use agent_knights_core::{MessageNarrator, TokenConfig};
use agent_knights_mcp::{AgentKnightsMcpServer, ResultFormat, set_result_format};
use agent_knights_mtg::sync_oracle_cards;
use agent_knights_simulator::{
    DEFAULT_ACTION_TIMEOUT_SECONDS, DEFAULT_DECK_IMPORTER_USER_AGENT, DEFAULT_MAX_TURNS, DEFAULT_MESSAGE_TIMEOUT_SECONDS,
    Simulator, SimulatorConfig, StoreConfig,
};
use agent_knights_web::{
    AgentKnightsWeb,
    tts::{TtsConfig, TtsService},
};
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
    #[arg(long, env = "DATABASE_URL")]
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
    /// Server TTS adapter id: `openai` or `elevenlabs` (unset/`off` disables narration).
    #[arg(long, env = "AGENT_KNIGHTS_TTS_ADAPTER")]
    tts_adapter: Option<String>,
    /// Provider API key for the configured TTS adapter.
    #[arg(long, env = "AGENT_KNIGHTS_TTS_API_KEY")]
    tts_api_key: Option<String>,
    /// TTS provider model (defaults: `gpt-4o-mini-tts` / `eleven_v4`).
    #[arg(long, env = "AGENT_KNIGHTS_TTS_MODEL")]
    tts_model: Option<String>,
    /// Comma-separated voice ids assigned to seats in slot order (`slot % len`).
    #[arg(long, env = "AGENT_KNIGHTS_TTS_VOICES", value_delimiter = ',')]
    tts_voices: Vec<String>,
    /// Optional voice id for the admin slot.
    #[arg(long, env = "AGENT_KNIGHTS_TTS_ADMIN_VOICE")]
    tts_admin_voice: Option<String>,
    /// Synthesis request timeout in milliseconds.
    #[arg(long, env = "AGENT_KNIGHTS_TTS_TIMEOUT_MS")]
    tts_timeout_ms: Option<u64>,
    /// Clip cache lifetime in minutes (`0` keeps clips forever).
    #[arg(long, env = "AGENT_KNIGHTS_TTS_CACHE_TTL_MINUTES")]
    tts_cache_ttl_minutes: Option<u64>,
    /// Delivery prompt for expressive adapters (`off`/empty clears it).
    #[arg(long, env = "AGENT_KNIGHTS_TTS_INSTRUCTIONS")]
    tts_instructions: Option<String>,
    /// Speech speed multiplier (`0.25..=4.0`).
    #[arg(long, env = "AGENT_KNIGHTS_TTS_SPEED")]
    tts_speed: Option<f32>,
    /// OpenAI-compatible chat-completions API key for integrated agents (DeepSeek by default; falls back to `DEEPSEEK_API_KEY`).
    #[arg(long, env = "AGENT_KNIGHTS_AGENT_API_KEY")]
    agent_api_key: Option<String>,
    /// Base URL for the integrated-agent model (DeepSeek default: https://api.deepseek.com).
    #[arg(long, env = "AGENT_KNIGHTS_AGENT_BASE_URL", default_value = "https://api.deepseek.com")]
    agent_base_url: String,
    /// Model name for integrated agents (DeepSeek default: deepseek-chat).
    #[arg(long, env = "AGENT_KNIGHTS_AGENT_MODEL", default_value = "deepseek-chat")]
    agent_model: String,
    /// Per-request timeout in seconds for integrated-agent model calls.
    #[arg(long, env = "AGENT_KNIGHTS_AGENT_TIMEOUT_SECONDS", default_value_t = 90)]
    agent_timeout_seconds: u64,
    /// Token budget for an integrated seat's trimmed conversation history (system prompt counts separately).
    #[arg(long, env = "AGENT_KNIGHTS_AGENT_MAX_CONTEXT_TOKENS", default_value_t = 24_000)]
    agent_max_context_tokens: usize,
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

struct WebService {
    router: Router,
    listener: tokio::net::TcpListener,
    mcp: AgentKnightsMcpServer,
}

fn tts_config(args: &Args) -> TtsConfig {
    TtsConfig {
        adapter: args.tts_adapter.clone(),
        api_key: args.tts_api_key.clone(),
        model: args.tts_model.clone(),
        voices: args.tts_voices.clone(),
        admin_voice: args.tts_admin_voice.clone(),
        timeout_ms: args.tts_timeout_ms,
        cache_ttl_minutes: args.tts_cache_ttl_minutes,
        instructions: args.tts_instructions.clone(),
        speed: args.tts_speed,
    }
}

async fn bind_web_service(args: &Args, simulator: &Simulator, harness: Option<&HarnessManager>) -> Result<WebService> {
    let games = simulator.game_service().clone();
    let thoughts = simulator.thought_service().clone();
    let tts = TtsService::from_config(tts_config(args), Some(simulator.message_audio_store()));
    let narrator = tts.clone().map(|tts| tts as Arc<dyn MessageNarrator>);
    let mut web = AgentKnightsWeb::new(games.clone(), thoughts.clone()).with_tts(tts);
    if let Some(harness) = harness {
        let hook_harness = harness.clone();
        web = web.with_agent_settings_hook(Arc::new(move |game_id, seat_agents| {
            hook_harness.sync_game_settings(game_id, seat_agents);
        }));
    }
    let api_key = require_mcp_api_key(args)?;
    let mcp = AgentKnightsMcpServer::new(games, thoughts)
        .with_admin_api_key(api_key)
        .with_message_narrator(narrator);
    let router = http_router(&web, &mcp, args);
    let listener = tokio::net::TcpListener::bind(&args.web_addr)
        .await
        .with_context(|| format!("bind web adapter at {}", args.web_addr))?;
    Ok(WebService { router, listener, mcp })
}

fn agent_api_key(args: &Args) -> Option<String> {
    args.agent_api_key
        .clone()
        .or_else(|| std::env::var("DEEPSEEK_API_KEY").ok())
        .map(|key| key.trim().to_owned())
        .filter(|key| !key.is_empty())
}

fn build_harness(args: &Args, simulator: &Simulator) -> Result<Option<HarnessManager>> {
    let Some(api_key) = agent_api_key(args) else {
        return Ok(None);
    };
    let model_config = OpenAiCompatibleConfig::deepseek(api_key)
        .with_base_url(args.agent_base_url.clone())
        .with_model(args.agent_model.clone())
        .with_timeout(StdDuration::from_secs(args.agent_timeout_seconds.max(1)));
    let model = Arc::new(OpenAiCompatibleModel::new(model_config)?);
    let tools = AgentTools::new(simulator.game_service().clone(), simulator.thought_service().clone());
    let session_config = AgentSessionConfig {
        max_context_tokens: args.agent_max_context_tokens,
        ..AgentSessionConfig::default()
    };
    let harness = HarnessManager::new(simulator.game_service().clone(), tools, model, session_config);
    let hook_harness = harness.clone();
    simulator
        .game_service()
        .set_game_live_hook(Some(Arc::new(move |game_id| hook_harness.on_game_live(game_id))));
    Ok(Some(harness))
}

fn duration_from_millis(value: u64, flag: &str) -> Result<Duration> {
    let milliseconds = i64::try_from(value).with_context(|| format!("{flag} is too large"))?;
    Duration::try_milliseconds(milliseconds).with_context(|| format!("{flag} is out of range"))
}

fn simulator_config(args: &Args) -> Result<SimulatorConfig> {
    let store = match (&args.database_url, &args.store_path) {
        (Some(_), Some(_)) => anyhow::bail!("--database-url and --store-path cannot both be set"),
        (Some(database_url), None) => StoreConfig::Postgres(database_url.clone()),
        (None, Some(path)) => StoreConfig::Sqlite(path.clone()),
        (None, None) => StoreConfig::Memory,
    };
    let persistent = match &store {
        StoreConfig::Memory => false,
        StoreConfig::Sqlite(_) | StoreConfig::Postgres(_) => true,
    };
    let token_config = match &args.signing_secret {
        Some(secret) => TokenConfig::new(
            args.token_issuer.clone(),
            secret.clone().into_bytes(),
            Duration::seconds(args.token_ttl_seconds),
        ),
        None => {
            if persistent {
                anyhow::bail!(
                    "AGENT_KNIGHTS_SIGNING_SECRET is required when persistent storage is configured \
                     (DATABASE_URL or AGENT_KNIGHTS_STORE_PATH)"
                );
            }
            eprintln!("warning: AGENT_KNIGHTS_SIGNING_SECRET is unset; using an ephemeral signing secret");
            TokenConfig::ephemeral()
                .with_issuer(args.token_issuer.clone())
                .with_ttl(Duration::seconds(args.token_ttl_seconds))
        }
    };
    let message_timeout = duration_from_millis(args.message_timeout_ms, "AGENT_KNIGHTS_MESSAGE_TIMEOUT_MS")?;
    let action_timeout = duration_from_millis(args.action_timeout_ms, "AGENT_KNIGHTS_ACTION_TIMEOUT_MS")?;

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
            let _harness = build_harness(&args, &simulator)?;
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
            let harness = build_harness(&args, &simulator)?;
            let WebService { router, listener, .. } = bind_web_service(&args, &simulator, harness.as_ref()).await?;
            eprintln!(
                "agent-knights web listening on http://{} (MCP at http://{}/mcp)",
                args.web_addr, args.web_addr
            );
            let app = router.into_make_service_with_connect_info::<std::net::SocketAddr>();
            let result = axum::serve(listener, app).await.context("serve web adapter");
            simulator.shutdown();
            result
        }
        RunMode::All => {
            let config = simulator_config(&args)?;
            let simulator = Simulator::from_config(config).await.context("start simulator")?;
            let harness = build_harness(&args, &simulator)?;
            let WebService { router, listener, mcp } = bind_web_service(&args, &simulator, harness.as_ref()).await?;
            eprintln!(
                "agent-knights combined service: MCP on stdio and http://{}/mcp, web on http://{}",
                args.web_addr, args.web_addr
            );
            let app = router.into_make_service_with_connect_info::<std::net::SocketAddr>();
            let mut web_task = tokio::spawn(async move { axum::serve(listener, app).await });
            let service = mcp.serve(rmcp::transport::stdio()).await.context("serve MCP over stdio")?;
            enum Selected {
                Mcp(Result<(), anyhow::Error>),
                Web(Result<(), anyhow::Error>),
            }
            let selected = tokio::select! {
                wait = service.waiting() => Selected::Mcp(wait.context("wait for MCP client").map(|_| ())),
                joined = &mut web_task => Selected::Web(match joined {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(error)) => Err(anyhow::Error::new(error).context("serve web adapter")),
                    Err(error) => Err(anyhow::Error::new(error).context("join web adapter task")),
                }),
            };
            let outcome = match selected {
                Selected::Mcp(result) => {
                    web_task.abort();
                    let _ = web_task.await;
                    result
                }
                Selected::Web(result) => result,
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
