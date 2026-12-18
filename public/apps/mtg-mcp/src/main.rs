use anyhow::{Context, Result};
use clap::{Parser, ValueEnum};
use mtg_mcp::{
    core::{app::AppState, card_sync::sync_oracle_cards, config::Config},
    mcp::MtgMcpServer,
};
use rmcp::ServiceExt;

#[derive(Clone, Copy, Default, Debug, ValueEnum)]
enum RunMode {
    #[default]
    Server,
    SyncCards,
}

#[derive(Parser, Debug)]
#[command(version, about = "Commander playtesting MCP server")]
struct Args {
    #[arg(value_enum, default_value_t = RunMode::default())]
    mode: RunMode,
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    match Args::parse().mode {
        RunMode::Server => {
            let state = AppState::from_env().await?;
            let server = MtgMcpServer::new(state);
            let service = server.serve(rmcp::transport::stdio()).await?;
            service.waiting().await?;
            Ok(())
        }
        RunMode::SyncCards => {
            let config = Config::from_env_with_dotenv().context("load mtg-mcp configuration")?;
            let report = sync_oracle_cards(&config.cards_json(), &config.scryfall_user_agent).await?;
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
