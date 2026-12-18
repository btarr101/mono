use std::{
    fmt,
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use serde::{
    Deserialize, Deserializer as _,
    de::{Error as _, SeqAccess, Visitor},
};
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

const BULK_DATA_URL: &str = "https://api.scryfall.com/bulk-data";

#[derive(Clone, Debug)]
pub struct CardSyncReport {
    pub count: usize,
    pub updated_at: Option<String>,
    pub output: PathBuf,
}

#[derive(Deserialize)]
struct BulkDataList {
    data: Vec<BulkDataEntry>,
}

#[derive(Deserialize)]
struct BulkDataEntry {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    download_uri: String,
    #[serde(default)]
    jsonl_download_uri: Option<String>,
}

pub async fn sync_oracle_cards(output: &Path, user_agent: &str) -> Result<CardSyncReport> {
    let client = reqwest::Client::builder()
        .user_agent(user_agent)
        .build()
        .context("build Scryfall HTTP client")?;
    let list = client
        .get(BULK_DATA_URL)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .context("request Scryfall bulk-data list")?
        .error_for_status()
        .context("fetch Scryfall bulk-data list")?
        .json::<BulkDataList>()
        .await
        .context("parse Scryfall bulk-data list")?;

    let entry = list
        .data
        .into_iter()
        .find(|entry| entry.kind == "oracle_cards")
        .ok_or_else(|| anyhow::anyhow!("Scryfall bulk-data list has no oracle_cards entry"))?;
    let (source_url, gzipped) = match entry.jsonl_download_uri {
        Some(url) => (url, true),
        None if !entry.download_uri.is_empty() => (entry.download_uri, false),
        None => bail!("Scryfall oracle_cards entry has no download URI"),
    };
    let updated_at = entry.updated_at;

    let parent = output.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).with_context(|| format!("create card catalog directory {}", parent.display()))?;
    let token = Uuid::new_v4();
    let download_path = parent.join(format!(".cards-{token}.download"));
    let temp_output = parent.join(format!(".cards-{token}.tmp"));

    let result = async {
        download_to_file(&client, &source_url, &download_path).await?;
        let download = download_path.clone();
        let destination = temp_output.clone();
        let count = tokio::task::spawn_blocking(move || {
            if gzipped {
                convert_gzip_jsonl(&download, &destination)
            } else {
                convert_json_array(&download, &destination)
            }
        })
        .await
        .context("card catalog conversion task failed")??;

        tokio::fs::rename(&temp_output, output)
            .await
            .with_context(|| format!("replace card catalog {}", output.display()))?;
        Ok::<usize, anyhow::Error>(count)
    }
    .await;

    let _ = tokio::fs::remove_file(&download_path).await;
    match result {
        Ok(count) => Ok(CardSyncReport {
            count,
            updated_at,
            output: output.to_path_buf(),
        }),
        Err(error) => {
            let _ = tokio::fs::remove_file(&temp_output).await;
            Err(error)
        }
    }
}

async fn download_to_file(client: &reqwest::Client, url: &str, destination: &Path) -> Result<()> {
    let response = client
        .get(url)
        .header(
            reqwest::header::ACCEPT,
            "application/json, application/gzip, application/octet-stream",
        )
        .send()
        .await
        .with_context(|| format!("request Scryfall bulk data {url}"))?
        .error_for_status()
        .with_context(|| format!("fetch Scryfall bulk data {url}"))?;

    let mut stream = response.bytes_stream();
    let mut file = tokio::fs::File::create(destination)
        .await
        .with_context(|| format!("create temp download {}", destination.display()))?;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.with_context(|| format!("download Scryfall bulk data {url}"))?;
        file.write_all(&chunk).await.context("write temp card download")?;
    }
    file.flush().await.context("flush temp card download")?;
    Ok(())
}

fn convert_gzip_jsonl(source: &Path, destination: &Path) -> Result<usize> {
    let file = File::open(source).with_context(|| format!("open {}", source.display()))?;
    let reader = BufReader::new(GzDecoder::new(file));
    let mut writer = BufWriter::new(File::create(destination).with_context(|| format!("create {}", destination.display()))?);
    writer.write_all(b"[\n")?;

    let mut count = 0usize;
    for line in reader.lines() {
        let line = line.context("read Scryfall JSONL")?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let card: Value = serde_json::from_str(line).with_context(|| format!("parse Scryfall card line {}", count + 1))?;
        if count > 0 {
            writer.write_all(b",\n")?;
        }
        serde_json::to_writer(&mut writer, &card)?;
        count += 1;
    }

    writer.write_all(b"\n]\n")?;
    writer.flush()?;
    Ok(count)
}

fn convert_json_array(source: &Path, destination: &Path) -> Result<usize> {
    let file = File::open(source).with_context(|| format!("open {}", source.display()))?;
    let mut writer = BufWriter::new(File::create(destination).with_context(|| format!("create {}", destination.display()))?);
    writer.write_all(b"[\n")?;

    let mut deserializer = serde_json::Deserializer::from_reader(BufReader::new(file));
    let count = deserializer
        .deserialize_seq(CardArrayWriter {
            writer: &mut writer,
            count: 0,
        })
        .context("parse Scryfall card array")?;
    deserializer.end().context("parse Scryfall card array")?;

    writer.write_all(b"\n]\n")?;
    writer.flush()?;
    Ok(count)
}

struct CardArrayWriter<'a, W: Write> {
    writer: &'a mut W,
    count: usize,
}

impl<'de, W: Write> Visitor<'de> for CardArrayWriter<'_, W> {
    type Value = usize;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result { formatter.write_str("a Scryfall card array") }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut sequence: A) -> Result<usize, A::Error> {
        while let Some(card) = sequence.next_element::<Value>()? {
            if self.count > 0 {
                self.writer.write_all(b",\n").map_err(A::Error::custom)?;
            }
            serde_json::to_writer(&mut *self.writer, &card).map_err(A::Error::custom)?;
            self.count += 1;
        }
        Ok(self.count)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::GzEncoder};
    use serde_json::json;

    use super::*;

    fn temp_dir() -> PathBuf {
        let path = std::env::temp_dir().join(format!("mtg-mcp-card-sync-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn converts_gzip_jsonl_to_card_array() {
        let dir = temp_dir();
        let source = dir.join("cards.jsonl.gz");
        let destination = dir.join("cards.json");

        let mut encoder = GzEncoder::new(File::create(&source).unwrap(), Compression::default());
        writeln!(encoder, "{}", json!({"name": "Sol Ring"})).unwrap();
        writeln!(encoder, "{}", json!({"name": "Plains"})).unwrap();
        encoder.finish().unwrap();

        let count = convert_gzip_jsonl(&source, &destination).unwrap();
        assert_eq!(count, 2);

        let cards: Vec<Value> = serde_json::from_reader(File::open(&destination).unwrap()).unwrap();
        assert_eq!(cards[0]["name"], "Sol Ring");
        assert_eq!(cards[1]["name"], "Plains");

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn converts_plain_json_array() {
        let dir = temp_dir();
        let source = dir.join("cards.json");
        let destination = dir.join("cards-out.json");
        std::fs::write(&source, r#"[{"name":"Sol Ring"},{"name":"Plains"}]"#).unwrap();

        let count = convert_json_array(&source, &destination).unwrap();
        assert_eq!(count, 2);

        let cards: Vec<Value> = serde_json::from_reader(File::open(&destination).unwrap()).unwrap();
        assert_eq!(cards[0]["name"], "Sol Ring");
        assert_eq!(cards[1]["name"], "Plains");

        std::fs::remove_dir_all(dir).unwrap();
    }
}
