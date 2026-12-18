use std::path::PathBuf;

use serde::Deserialize;
use serde_inline_default::serde_inline_default;

#[serde_inline_default]
#[derive(Debug, Deserialize, Clone)]
pub struct Config {
    #[serde_inline_default(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data"))]
    pub mtg_mcp_data_dir: PathBuf,
    pub mtg_mcp_cards_json: Option<PathBuf>,
    pub database_url: Option<String>,
    #[serde_inline_default("mtg-mcp/0.1 (Commander playtesting)".to_string())]
    pub moxfield_user_agent: String,
    #[serde_inline_default("mtg-mcp/0.1 (Commander playtesting)".to_string())]
    pub scryfall_user_agent: String,
}

impl Config {
    pub fn from_env_with_dotenv() -> Result<Self, serde_envfile::Error> {
        #[cfg(debug_assertions)]
        {
            let env_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".env");
            let _ = dotenvy::from_filename(&env_path);
        }

        let _ = dotenvy::dotenv();
        serde_envfile::from_env()
    }

    pub fn cards_json(&self) -> PathBuf {
        self.mtg_mcp_cards_json
            .clone()
            .unwrap_or_else(|| self.mtg_mcp_data_dir.join("cards.json"))
    }

    pub fn database_url(&self) -> String {
        self.database_url
            .clone()
            .unwrap_or_else(|| format!("sqlite://{}", self.mtg_mcp_data_dir.join("mtg-mcp.sqlite3").display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_env_overrides_and_derives_paths() {
        let config: Config = serde_envfile::from_str("MTG_MCP_DATA_DIR=/var/lib/mtg\nMOXFIELD_USER_AGENT=test-agent\n").unwrap();
        assert_eq!(config.moxfield_user_agent, "test-agent");
        assert_eq!(config.cards_json(), PathBuf::from("/var/lib/mtg/cards.json"));
        assert_eq!(config.database_url(), "sqlite:///var/lib/mtg/mtg-mcp.sqlite3");
    }
}
