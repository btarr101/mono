use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};

use flate2::read::GzDecoder;
use futures_util::StreamExt;
use serde::{
    Deserialize, Deserializer,
    de::{SeqAccess, Visitor},
};
use serde_json::Value;
use uuid::Uuid;

use crate::error::{MtgError, MtgResult};

const BULK_DATA_URL: &str = "https://api.scryfall.com/bulk-data";

#[derive(Clone, Debug, PartialEq, Eq)]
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

pub async fn sync_oracle_cards(output: &Path, user_agent: &str) -> MtgResult<CardSyncReport> {
    let client = reqwest::Client::builder()
        .user_agent(user_agent)
        .build()
        .map_err(|error| MtgError::Catalog(format!("build Scryfall HTTP client: {error}")))?;
    let list = client
        .get(BULK_DATA_URL)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|error| MtgError::Catalog(format!("request Scryfall bulk-data list: {error}")))?
        .error_for_status()
        .map_err(|error| MtgError::Catalog(format!("fetch Scryfall bulk-data list: {error}")))?
        .json::<BulkDataList>()
        .await
        .map_err(|error| MtgError::Catalog(format!("parse Scryfall bulk-data list: {error}")))?;

    let entry = list
        .data
        .into_iter()
        .find(|entry| entry.kind == "oracle_cards")
        .ok_or_else(|| MtgError::Catalog("Scryfall bulk-data list has no oracle_cards entry".to_owned()))?;
    let (source_url, gzipped) = match entry.jsonl_download_uri {
        Some(url) => (url, true),
        None if !entry.download_uri.is_empty() => (entry.download_uri, false),
        None => {
            return Err(MtgError::Catalog(
                "Scryfall oracle_cards entry has no download URI".to_owned(),
            ));
        }
    };

    let parent = output.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)
        .map_err(|error| MtgError::Io(format!("create card catalog directory {}: {error}", parent.display())))?;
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
        .map_err(|error| MtgError::Io(format!("card catalog conversion task failed: {error}")))??;

        tokio::fs::rename(&temp_output, output)
            .await
            .map_err(|error| MtgError::Io(format!("replace card catalog {}: {error}", output.display())))?;
        Ok::<usize, MtgError>(count)
    }
    .await;

    let _ = tokio::fs::remove_file(&download_path).await;
    match result {
        Ok(count) => Ok(CardSyncReport {
            count,
            updated_at: entry.updated_at,
            output: output.to_path_buf(),
        }),
        Err(error) => {
            let _ = tokio::fs::remove_file(&temp_output).await;
            Err(error)
        }
    }
}

async fn download_to_file(client: &reqwest::Client, url: &str, destination: &Path) -> MtgResult<()> {
    let response = client
        .get(url)
        .header(
            reqwest::header::ACCEPT,
            "application/json, application/gzip, application/octet-stream",
        )
        .send()
        .await
        .map_err(|error| MtgError::Io(format!("request Scryfall bulk data {url}: {error}")))?
        .error_for_status()
        .map_err(|error| MtgError::Io(format!("fetch Scryfall bulk data {url}: {error}")))?;

    let mut stream = response.bytes_stream();
    let mut file = tokio::fs::File::create(destination)
        .await
        .map_err(|error| MtgError::Io(format!("create temp download {}: {error}", destination.display())))?;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| MtgError::Io(format!("download Scryfall bulk data {url}: {error}")))?;
        tokio::io::AsyncWriteExt::write_all(&mut file, &chunk)
            .await
            .map_err(|error| MtgError::Io(format!("write temp card download: {error}")))?;
    }
    tokio::io::AsyncWriteExt::flush(&mut file)
        .await
        .map_err(|error| MtgError::Io(format!("flush temp card download: {error}")))?;
    Ok(())
}

fn convert_gzip_jsonl(source: &Path, destination: &Path) -> MtgResult<usize> {
    let file = File::open(source).map_err(|error| MtgError::Io(format!("open {}: {error}", source.display())))?;
    let reader = BufReader::new(GzDecoder::new(file));
    let mut writer = BufWriter::new(
        File::create(destination).map_err(|error| MtgError::Io(format!("create {}: {error}", destination.display())))?,
    );
    writer
        .write_all(b"[\n")
        .map_err(|error| MtgError::Io(format!("write {}: {error}", destination.display())))?;

    let mut count = 0usize;
    for line in reader.lines() {
        let line = line.map_err(|error| MtgError::Io(format!("read Scryfall JSONL: {error}")))?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let card: Value = serde_json::from_str(line)
            .map_err(|error| MtgError::Catalog(format!("parse Scryfall card line {}: {error}", count + 1)))?;
        if count > 0 {
            writer
                .write_all(b",\n")
                .map_err(|error| MtgError::Io(format!("write {}: {error}", destination.display())))?;
        }
        serde_json::to_writer(&mut writer, &card)
            .map_err(|error| MtgError::Catalog(format!("serialize Scryfall card: {error}")))?;
        count += 1;
    }

    writer
        .write_all(b"\n]\n")
        .map_err(|error| MtgError::Io(format!("write {}: {error}", destination.display())))?;
    writer
        .flush()
        .map_err(|error| MtgError::Io(format!("flush {}: {error}", destination.display())))?;
    Ok(count)
}

fn convert_json_array(source: &Path, destination: &Path) -> MtgResult<usize> {
    let file = File::open(source).map_err(|error| MtgError::Io(format!("open {}: {error}", source.display())))?;
    let mut writer = BufWriter::new(
        File::create(destination).map_err(|error| MtgError::Io(format!("create {}: {error}", destination.display())))?,
    );
    writer
        .write_all(b"[\n")
        .map_err(|error| MtgError::Io(format!("write {}: {error}", destination.display())))?;

    let mut deserializer = serde_json::Deserializer::from_reader(BufReader::new(file));
    let count = Deserializer::deserialize_seq(
        &mut deserializer,
        CardArrayWriter {
            writer: &mut writer,
            count: 0,
        },
    )
    .map_err(|error| {
        if error.is_data() {
            MtgError::Catalog(format!("parse Scryfall card array: {error}"))
        } else {
            MtgError::Io(format!("write {}: {error}", destination.display()))
        }
    })?;
    deserializer
        .end()
        .map_err(|error| MtgError::Catalog(format!("parse Scryfall card array: {error}")))?;

    writer
        .write_all(b"\n]\n")
        .map_err(|error| MtgError::Io(format!("write {}: {error}", destination.display())))?;
    writer
        .flush()
        .map_err(|error| MtgError::Io(format!("flush {}: {error}", destination.display())))?;
    Ok(count)
}

struct CardArrayWriter<'a> {
    writer: &'a mut BufWriter<File>,
    count: usize,
}

impl<'de> Visitor<'de> for CardArrayWriter<'_> {
    type Value = usize;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("an array of card records")
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut sequence: A) -> Result<Self::Value, A::Error> {
        while let Some(card) = sequence.next_element::<Value>()? {
            if self.count > 0 {
                self.writer.write_all(b",\n").map_err(serde::de::Error::custom)?;
            }
            serde_json::to_writer(&mut *self.writer, &card).map_err(serde::de::Error::custom)?;
            self.count += 1;
        }
        Ok(self.count)
    }
}
