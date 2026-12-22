use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use reqwest::Url;
use serde_json::Value;

use crate::error::{DeckImportError, IoError, MtgError, MtgResult};

const MOXFIELD_SPACING: Duration = Duration::from_secs(2);
const MAX_DECK_FILE_BYTES: u64 = 1_000_000;

fn has_deck_file_extension(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
        return false;
    };
    for allowed in ["txt", "deck", "dec", "dek", "dck", "mwcdeck", "cod"] {
        if extension.eq_ignore_ascii_case(allowed) {
            return true;
        }
    }
    false
}

#[derive(Clone)]
pub struct DeckImporter {
    client: reqwest::Client,
    next_moxfield_request: Arc<Mutex<Instant>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedDeckInput {
    pub text: String,
    pub source: Option<String>,
    pub suggested_name: String,
}

impl DeckImporter {
    pub fn new(user_agent: &str) -> MtgResult<Self> {
        let client = reqwest::Client::builder()
            .user_agent(user_agent)
            .build()
            .map_err(|error| MtgError::DeckImport(DeckImportError::BuildClient(error)))?;
        Ok(Self {
            client,
            next_moxfield_request: Arc::new(Mutex::new(Instant::now())),
        })
    }

    pub async fn resolve(&self, input: &str, fallback_name: &str) -> MtgResult<ResolvedDeckInput> {
        let trimmed = input.trim();
        if is_url(trimmed) {
            let (text, suggested_name) = self.import_url(trimmed).await?;
            return Ok(ResolvedDeckInput {
                text,
                source: Some(trimmed.to_owned()),
                suggested_name,
            });
        }

        let metadata = tokio::fs::metadata(trimmed).await.ok();
        let is_file = !trimmed.contains('\n')
            && has_deck_file_extension(Path::new(trimmed))
            && metadata.as_ref().is_some_and(|metadata| metadata.is_file());
        if is_file {
            if metadata.as_ref().is_some_and(|metadata| metadata.len() > MAX_DECK_FILE_BYTES) {
                return Err(MtgError::DeckImport(DeckImportError::FileTooLarge {
                    path: PathBuf::from(trimmed),
                    max_bytes: MAX_DECK_FILE_BYTES,
                }));
            }
            let text = tokio::fs::read_to_string(trimmed).await.map_err(|source| {
                MtgError::Io(IoError::ReadFile {
                    path: PathBuf::from(trimmed),
                    source,
                })
            })?;
            let suggested_name = Path::new(trimmed)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|stem| !stem.trim().is_empty())
                .unwrap_or(fallback_name)
                .to_owned();
            return Ok(ResolvedDeckInput {
                text,
                source: Some(trimmed.to_owned()),
                suggested_name,
            });
        }

        Ok(ResolvedDeckInput {
            text: trimmed.to_owned(),
            source: None,
            suggested_name: fallback_name.to_owned(),
        })
    }

    async fn import_url(&self, url: &str) -> MtgResult<(String, String)> {
        let parsed = Url::parse(url).map_err(|error| {
            MtgError::DeckImport(DeckImportError::ParseUrl {
                url: url.to_owned(),
                reason: error.to_string(),
            })
        })?;
        let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
        let deck_id = deck_id_from_url(&parsed)
            .ok_or_else(|| MtgError::DeckImport(DeckImportError::MissingDeckId { url: url.to_owned() }))?;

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
            _ => Err(MtgError::UnsupportedDeckSource { host }),
        }
    }

    async fn wait_for_moxfield_slot(&self) {
        let wait = {
            let mut next_allowed = self
                .next_moxfield_request
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let now = Instant::now();
            let slot = (*next_allowed).max(now);
            *next_allowed = slot + MOXFIELD_SPACING;
            slot.saturating_duration_since(now)
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }

    async fn fetch_json(&self, url: &str) -> MtgResult<Value> {
        let response = self
            .client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|source| {
                MtgError::DeckImport(DeckImportError::Request {
                    url: url.to_owned(),
                    source,
                })
            })?
            .error_for_status()
            .map_err(|source| {
                MtgError::DeckImport(DeckImportError::Fetch {
                    url: url.to_owned(),
                    source,
                })
            })?;
        response.json().await.map_err(|source| {
            MtgError::DeckImport(DeckImportError::ParseJson {
                url: url.to_owned(),
                source,
            })
        })
    }
}

fn parse_moxfield_payload(payload: &Value) -> MtgResult<String> {
    let boards = payload.get("boards").unwrap_or(payload);
    let commanders = boards.get("commanders").or_else(|| payload.get("commanders"));
    let mainboard = boards
        .get("mainboard")
        .or_else(|| boards.get("deck"))
        .or_else(|| payload.get("mainboard"));

    let mut commander_lines = Vec::new();
    collect_board_entries(commanders, &mut commander_lines);
    if commander_lines.is_empty() {
        return Err(MtgError::DeckImport(DeckImportError::MoxfieldNoCommanderBoard));
    }
    let mut mainboard_lines = Vec::new();
    collect_board_entries(mainboard, &mut mainboard_lines);
    if mainboard_lines.is_empty() {
        return Err(MtgError::DeckImport(DeckImportError::MoxfieldNoMainboard));
    }
    Ok(join_sections(&commander_lines, &mainboard_lines))
}

fn collect_board_entries(board: Option<&Value>, lines: &mut Vec<String>) {
    let Some(board) = board else {
        return;
    };
    let entries = board.get("cards").unwrap_or(board);
    match entries {
        Value::Array(items) => {
            for item in items {
                if let Some(line) = entry_to_line(item) {
                    lines.push(line);
                }
            }
        }
        Value::Object(map) => {
            for (key, value) in map {
                if let Some(line) = entry_to_line(value) {
                    lines.push(line);
                } else if let Some(name) = value.as_str() {
                    if key.chars().all(|ch| ch.is_ascii_digit()) {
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

fn parse_archidekt_payload(payload: &Value) -> MtgResult<String> {
    let cards = payload
        .get("cards")
        .and_then(Value::as_array)
        .ok_or_else(|| MtgError::DeckImport(DeckImportError::ArchidektNoCardsArray))?;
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
        let quantity = entry.get("quantity").and_then(Value::as_u64).unwrap_or(1);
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
        return Err(MtgError::DeckImport(DeckImportError::ArchidektNoCommanderCategory));
    }
    if mainboard_lines.is_empty() {
        return Err(MtgError::DeckImport(DeckImportError::ArchidektNoMainboard));
    }
    Ok(join_sections(&commander_lines, &mainboard_lines))
}

fn join_sections(commander: &[String], mainboard: &[String]) -> String {
    crate::deck::format_decklist_sections(commander.iter().map(String::as_str), mainboard.iter().map(String::as_str))
}

fn is_url(input: &str) -> bool {
    let lower = input.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn deck_id_from_url(url: &Url) -> Option<String> {
    let segments = url.path_segments()?;
    let mut iter = segments.skip_while(|segment| !segment.eq_ignore_ascii_case("decks"));
    let _ = iter.next();
    iter.next()
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_moxfield_payload() {
        let payload = json!({
            "boards": {
                "commanders": {"cards": {"a": {"quantity": 1, "card": {"name": "Isamaru, Hound of Konda"}}}},
                "mainboard": {"cards": {"b": {"quantity": 99, "card": {"name": "Plains"}}}}
            }
        });
        let text = parse_moxfield_payload(&payload).unwrap();
        assert!(text.contains("Commander\n1 Isamaru, Hound of Konda"));
        assert!(text.contains("Deck\n99 Plains"));
    }

    #[test]
    fn parses_archidekt_payload() {
        let payload = json!({
            "cards": [
                {"quantity": 1, "categories": ["Commander"], "card": {"oracleCard": {"name": "Isamaru, Hound of Konda"}}},
                {"quantity": 99, "categories": ["Land"], "card": {"oracleCard": {"name": "Plains"}}}
            ]
        });
        let text = parse_archidekt_payload(&payload).unwrap();
        assert!(text.contains("Commander\n1 Isamaru, Hound of Konda"));
        assert!(text.contains("Deck\n99 Plains"));
    }

    #[test]
    fn extracts_deck_id_from_url() {
        let url = Url::parse("https://www.moxfield.com/decks/abc123?foo=bar").unwrap();
        assert_eq!(deck_id_from_url(&url).as_deref(), Some("abc123"));
    }

    #[tokio::test]
    async fn resolves_only_known_deck_file_extensions() {
        let importer = DeckImporter::new("agent-knights-tests").unwrap();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("agent-knights-import-{stamp}.txt"));
        let no_extension = std::env::temp_dir().join(format!("agent-knights-import-{stamp}"));
        std::fs::write(&path, "Deck\n1 Sol Ring\n").unwrap();
        std::fs::write(&no_extension, "Deck\n1 Sol Ring\n").unwrap();

        let resolved = importer.resolve(path.to_str().unwrap(), "fallback").await.unwrap();
        assert_eq!(resolved.text, "Deck\n1 Sol Ring\n");
        assert_eq!(resolved.source.as_deref(), path.to_str());

        let raw = importer.resolve(no_extension.to_str().unwrap(), "fallback").await.unwrap();
        assert_eq!(raw.source, None);
        assert_eq!(raw.suggested_name, "fallback");

        std::fs::remove_file(path).ok();
        std::fs::remove_file(no_extension).ok();
    }
}
