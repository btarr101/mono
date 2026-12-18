use std::{fs, path::Path, sync::Arc, time::Duration};

use anyhow::{Context, Result, anyhow, bail};
use parking_lot::Mutex;
use serde_json::Value;
use tokio::time::{Instant, sleep};

#[derive(Clone)]
pub struct DeckImporter {
    client: reqwest::Client,
    next_moxfield_request: Arc<Mutex<Instant>>,
}

#[derive(Clone, Debug)]
pub struct ResolvedDeckInput {
    pub text: String,
    pub source: Option<String>,
    pub suggested_name: String,
}

impl DeckImporter {
    pub fn new(user_agent: &str) -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(user_agent)
            .default_headers({
                let mut headers = reqwest::header::HeaderMap::new();
                headers.insert(
                    reqwest::header::ACCEPT,
                    reqwest::header::HeaderValue::from_static("application/json"),
                );
                headers
            })
            .build()
            .context("build deck import HTTP client")?;
        Ok(Self {
            client,
            next_moxfield_request: Arc::new(Mutex::new(Instant::now())),
        })
    }

    pub async fn resolve(&self, input: &str, fallback_name: &str) -> Result<ResolvedDeckInput> {
        let trimmed = input.trim();
        if is_url(trimmed) {
            let (text, suggested_name) = self.import_url(trimmed).await?;
            return Ok(ResolvedDeckInput {
                text,
                source: Some(trimmed.to_string()),
                suggested_name,
            });
        }

        if !trimmed.contains('\n') && Path::new(trimmed).is_file() {
            let text = fs::read_to_string(trimmed).with_context(|| format!("read deck file {trimmed}"))?;
            let suggested_name = Path::new(trimmed)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|stem| !stem.trim().is_empty())
                .unwrap_or(fallback_name)
                .to_string();
            return Ok(ResolvedDeckInput {
                text,
                source: Some(trimmed.to_string()),
                suggested_name,
            });
        }

        Ok(ResolvedDeckInput {
            text: trimmed.to_string(),
            source: None,
            suggested_name: fallback_name.to_string(),
        })
    }

    async fn import_url(&self, url: &str) -> Result<(String, String)> {
        let host = url_host(url).unwrap_or_default().to_ascii_lowercase();
        let deck_id = deck_id_from_url(url).ok_or_else(|| anyhow!("could not find a deck id in URL: {url}"))?;

        match host.as_str() {
            "moxfield.com" | "www.moxfield.com" => {
                self.wait_for_moxfield_slot().await;
                let api_url = format!("https://api2.moxfield.com/v3/decks/all/{deck_id}");
                let payload = self.fetch_json(&api_url).await?;
                Ok((parse_moxfield_payload(&payload)?, format!("moxfield-{deck_id}")))
            }
            "archidekt.com" | "www.archidekt.com" => {
                let api_url = format!("https://archidekt.com/api/decks/{deck_id}/");
                let payload = self.fetch_json(&api_url).await?;
                Ok((parse_archidekt_payload(&payload)?, format!("archidekt-{deck_id}")))
            }
            _ => bail!("unsupported deck URL host: {host}"),
        }
    }

    /// Moxfield rate limits at 1 req/sec and threatens blocks; stay well clear.
    async fn wait_for_moxfield_slot(&self) {
        let wait = {
            let mut next_allowed = self.next_moxfield_request.lock();
            let now = Instant::now();
            let slot = (*next_allowed).max(now);
            *next_allowed = slot + Duration::from_secs(2);
            slot.saturating_duration_since(now)
        };
        if !wait.is_zero() {
            sleep(wait).await;
        }
    }

    async fn fetch_json(&self, url: &str) -> Result<Value> {
        let response = self
            .client
            .get(url)
            .send()
            .await
            .with_context(|| format!("request {url}"))?
            .error_for_status()
            .with_context(|| format!("fetch {url}"))?;
        response.json().await.with_context(|| format!("parse JSON from {url}"))
    }
}

fn parse_moxfield_payload(payload: &Value) -> Result<String> {
    let boards = payload.get("boards").unwrap_or(payload);
    let commanders = boards.get("commanders").or_else(|| payload.get("commanders"));
    let mainboard = boards
        .get("mainboard")
        .or_else(|| boards.get("deck"))
        .or_else(|| payload.get("mainboard"));

    let mut commander_lines = Vec::new();
    collect_board_entries(commanders, &mut commander_lines);
    if commander_lines.is_empty() {
        bail!("Moxfield deck has no Commander board");
    }

    let mut mainboard_lines = Vec::new();
    collect_board_entries(mainboard, &mut mainboard_lines);
    if mainboard_lines.is_empty() {
        bail!("Moxfield deck has no mainboard cards");
    }

    Ok(join_deck_sections(&commander_lines, &mainboard_lines))
}

fn collect_board_entries(board: Option<&Value>, lines: &mut Vec<String>) {
    let Some(board) = board else {
        return;
    };
    let cards = board.get("cards").unwrap_or(board);
    match cards {
        Value::Array(entries) => {
            for entry in entries {
                if let Some(line) = entry_to_line(entry) {
                    lines.push(line);
                }
            }
        }
        Value::Object(entries) => {
            for (key, entry) in entries {
                if let Some(line) = entry_to_line(entry) {
                    lines.push(line);
                } else if entry.is_string() && key.chars().all(|ch| ch.is_ascii_digit()) {
                    if let Some(name) = entry.as_str() {
                        lines.push(format!("1 {name}"));
                    }
                }
            }
        }
        Value::String(name) => lines.push(format!("1 {name}")),
        _ => {}
    }
}

fn entry_to_line(entry: &Value) -> Option<String> {
    if let Some(name) = entry.as_str() {
        return Some(format!("1 {name}"));
    }
    let name = entry
        .pointer("/card/name")
        .or_else(|| entry.get("name"))
        .and_then(Value::as_str)?;
    let quantity = entry
        .get("quantity")
        .or_else(|| entry.get("count"))
        .and_then(Value::as_u64)
        .unwrap_or(1);
    Some(format!("{quantity} {name}"))
}

fn parse_archidekt_payload(payload: &Value) -> Result<String> {
    let cards = payload
        .get("cards")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("Archidekt payload has no cards array"))?;

    let mut commander_lines = Vec::new();
    let mut mainboard_lines = Vec::new();
    for entry in cards {
        let Some(name) = entry
            .pointer("/card/oracleCard/name")
            .or_else(|| entry.pointer("/card/name"))
            .or_else(|| entry.get("name"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let quantity = entry.get("quantity").and_then(Value::as_u64).unwrap_or(1);
        let categories = entry
            .get("categories")
            .and_then(Value::as_array)
            .map(|categories| {
                categories
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_ascii_lowercase)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if categories
            .iter()
            .any(|category| category == "sideboard" || category == "maybeboard")
        {
            continue;
        }
        let line = format!("{quantity} {name}");
        if categories.iter().any(|category| category == "commander")
            || entry.get("isCommander").and_then(Value::as_bool) == Some(true)
        {
            commander_lines.push(line);
        } else {
            mainboard_lines.push(line);
        }
    }

    if commander_lines.is_empty() {
        bail!("Archidekt deck has no Commander category");
    }
    if mainboard_lines.is_empty() {
        bail!("Archidekt deck has no mainboard cards");
    }

    Ok(join_deck_sections(&commander_lines, &mainboard_lines))
}

fn join_deck_sections(commander: &[String], mainboard: &[String]) -> String {
    let mut output = String::from("Commander\n");
    for line in commander {
        output.push_str(line);
        output.push('\n');
    }
    output.push_str("\nDeck\n");
    for line in mainboard {
        output.push_str(line);
        output.push('\n');
    }
    output
}

fn is_url(input: &str) -> bool {
    let lower = input.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn url_host(url: &str) -> Option<&str> {
    let without_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    without_scheme.split(['/', '?', '#']).next().filter(|host| !host.is_empty())
}

fn deck_id_from_url(url: &str) -> Option<&str> {
    url.split(['?', '#'])
        .next()
        .unwrap_or(url)
        .split('/')
        .skip_while(|segment| !segment.eq_ignore_ascii_case("decks"))
        .nth(1)
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_moxfield_shape() {
        let payload = json!({
            "boards": {
                "commanders": {
                    "cards": {
                        "a": {"quantity": 1, "card": {"name": "Isamaru, Hound of Konda"}}
                    }
                },
                "mainboard": {
                    "cards": {
                        "b": {"quantity": 99, "card": {"name": "Plains"}}
                    }
                }
            }
        });
        let text = parse_moxfield_payload(&payload).unwrap();
        assert!(text.contains("Commander\n1 Isamaru, Hound of Konda"));
        assert!(text.contains("Deck\n99 Plains"));
    }

    #[test]
    fn parses_archidekt_shape() {
        let payload = json!({
            "cards": [
                {
                    "quantity": 1,
                    "categories": ["Commander"],
                    "card": {"oracleCard": {"name": "Isamaru, Hound of Konda"}}
                },
                {
                    "quantity": 99,
                    "categories": ["Land"],
                    "card": {"oracleCard": {"name": "Plains"}}
                }
            ]
        });
        let text = parse_archidekt_payload(&payload).unwrap();
        assert!(text.contains("Commander\n1 Isamaru, Hound of Konda"));
        assert!(text.contains("Deck\n99 Plains"));
    }
}
