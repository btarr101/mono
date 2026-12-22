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

use crate::error::{CatalogError, IoError, MtgError, MtgResult};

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
        .map_err(|error| MtgError::Catalog(CatalogError::BuildScryfallClient(error)))?;
    let list = client
        .get(BULK_DATA_URL)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|error| MtgError::Catalog(CatalogError::RequestScryfallBulkData(error)))?
        .error_for_status()
        .map_err(|error| MtgError::Catalog(CatalogError::FetchScryfallBulkData(error)))?
        .json::<BulkDataList>()
        .await
        .map_err(|error| MtgError::Catalog(CatalogError::ParseScryfallBulkData(error)))?;

    let entry = list
        .data
        .into_iter()
        .find(|entry| entry.kind == "oracle_cards")
        .ok_or_else(|| MtgError::Catalog(CatalogError::MissingOracleCardsEntry))?;
    let (source_url, gzipped) = match entry.jsonl_download_uri {
        Some(url) => (url, true),
        None if !entry.download_uri.is_empty() => (entry.download_uri, false),
        None => {
            return Err(MtgError::Catalog(CatalogError::MissingOracleCardsDownloadUri));
        }
    };

    let parent = output.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|source| {
        MtgError::Io(IoError::CreateCatalogDirectory {
            path: parent.to_path_buf(),
            source,
        })
    })?;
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
        .map_err(|error| MtgError::Io(IoError::ConversionTask(error)))??;

        tokio::fs::rename(&temp_output, output).await.map_err(|source| {
            MtgError::Io(IoError::ReplaceCatalog {
                path: output.to_path_buf(),
                source,
            })
        })?;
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
        .map_err(|source| {
            MtgError::Io(IoError::RequestScryfallBulkData {
                url: url.to_owned(),
                source,
            })
        })?
        .error_for_status()
        .map_err(|source| {
            MtgError::Io(IoError::FetchScryfallBulkData {
                url: url.to_owned(),
                source,
            })
        })?;

    let mut stream = response.bytes_stream();
    let mut file = tokio::fs::File::create(destination).await.map_err(|source| {
        MtgError::Io(IoError::CreateTempDownload {
            path: destination.to_path_buf(),
            source,
        })
    })?;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|source| {
            MtgError::Io(IoError::DownloadScryfallBulkData {
                url: url.to_owned(),
                source,
            })
        })?;
        tokio::io::AsyncWriteExt::write_all(&mut file, &chunk)
            .await
            .map_err(|error| MtgError::Io(IoError::WriteTempDownload(error)))?;
    }
    tokio::io::AsyncWriteExt::flush(&mut file)
        .await
        .map_err(|error| MtgError::Io(IoError::FlushTempDownload(error)))?;
    Ok(())
}

fn convert_gzip_jsonl(source: &Path, destination: &Path) -> MtgResult<usize> {
    let file = File::open(source).map_err(|source_error| {
        MtgError::Io(IoError::OpenFile {
            path: source.to_path_buf(),
            source: source_error,
        })
    })?;
    let reader = BufReader::new(GzDecoder::new(file));
    let mut writer = BufWriter::new(File::create(destination).map_err(|source_error| {
        MtgError::Io(IoError::CreateFile {
            path: destination.to_path_buf(),
            source: source_error,
        })
    })?);
    writer.write_all(b"[\n").map_err(|source_error| {
        MtgError::Io(IoError::WriteFile {
            path: destination.to_path_buf(),
            source: source_error,
        })
    })?;

    let mut count = 0usize;
    for line in reader.lines() {
        let line = line.map_err(|error| MtgError::Io(IoError::ReadJsonl(error)))?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let card: Value = serde_json::from_str(line)
            .map_err(|source| MtgError::Catalog(CatalogError::ParseScryfallCardLine { line: count + 1, source }))?;
        if count > 0 {
            writer.write_all(b",\n").map_err(|source| {
                MtgError::Io(IoError::WriteFile {
                    path: destination.to_path_buf(),
                    source,
                })
            })?;
        }
        serde_json::to_writer(&mut writer, &card)
            .map_err(|error| MtgError::Catalog(CatalogError::SerializeScryfallCard(error)))?;
        count += 1;
    }

    writer.write_all(b"\n]\n").map_err(|source| {
        MtgError::Io(IoError::WriteFile {
            path: destination.to_path_buf(),
            source,
        })
    })?;
    writer.flush().map_err(|source| {
        MtgError::Io(IoError::FlushFile {
            path: destination.to_path_buf(),
            source,
        })
    })?;
    Ok(count)
}

fn convert_json_array(source: &Path, destination: &Path) -> MtgResult<usize> {
    let file = File::open(source).map_err(|source_error| {
        MtgError::Io(IoError::OpenFile {
            path: source.to_path_buf(),
            source: source_error,
        })
    })?;
    let mut writer = BufWriter::new(File::create(destination).map_err(|source_error| {
        MtgError::Io(IoError::CreateFile {
            path: destination.to_path_buf(),
            source: source_error,
        })
    })?);
    writer.write_all(b"[\n").map_err(|source_error| {
        MtgError::Io(IoError::WriteFile {
            path: destination.to_path_buf(),
            source: source_error,
        })
    })?;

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
            MtgError::Catalog(CatalogError::ParseScryfallCardArray(error))
        } else {
            MtgError::Io(IoError::WriteCatalogJson {
                path: destination.to_path_buf(),
                source: error,
            })
        }
    })?;
    deserializer
        .end()
        .map_err(|error| MtgError::Catalog(CatalogError::ParseScryfallCardArray(error)))?;

    writer.write_all(b"\n]\n").map_err(|source| {
        MtgError::Io(IoError::WriteFile {
            path: destination.to_path_buf(),
            source,
        })
    })?;
    writer.flush().map_err(|source| {
        MtgError::Io(IoError::FlushFile {
            path: destination.to_path_buf(),
            source,
        })
    })?;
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
