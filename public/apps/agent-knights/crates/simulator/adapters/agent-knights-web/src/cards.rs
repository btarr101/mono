use std::{
    collections::HashMap,
    fmt::{self, Display, Formatter},
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    sync::Arc,
};

use parking_lot::{Mutex, RwLock};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{SeqAccess, Visitor},
};

#[derive(Clone, Debug, Serialize)]
pub struct CardFaceDto {
    pub name: String,
    pub mana_cost: Option<String>,
    pub type_line: Option<String>,
    pub oracle_text: Option<String>,
    pub image_uri_small: Option<String>,
    pub image_uri_normal: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CardDetailsDto {
    pub name: String,
    pub oracle_id: Option<String>,
    pub mana_cost: Option<String>,
    pub type_line: String,
    pub oracle_text: Option<String>,
    pub color_identity: Vec<String>,
    pub power: Option<String>,
    pub toughness: Option<String>,
    pub image_uri_small: Option<String>,
    pub image_uri_normal: Option<String>,
    pub card_faces: Vec<CardFaceDto>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardIndexError(String);

impl Display for CardIndexError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result { formatter.write_str(&self.0) }
}

impl std::error::Error for CardIndexError {}

#[derive(Clone)]
pub struct CardIndex {
    inner: Arc<CardIndexInner>,
}

struct CardIndexInner {
    cards_json: PathBuf,
    state: RwLock<CardIndexState>,
    build_lock: Mutex<()>,
}

enum CardIndexState {
    Unloaded,
    Ready(Arc<HashMap<String, Arc<CardDetailsDto>>>),
}

impl CardIndex {
    pub fn new(cards_json: PathBuf) -> Self {
        let index = Self {
            inner: Arc::new(CardIndexInner {
                cards_json,
                state: RwLock::new(CardIndexState::Unloaded),
                build_lock: Mutex::new(()),
            }),
        };
        let warm = index.clone();
        std::thread::spawn(move || {
            if let Err(error) = warm.entries() {
                eprintln!(
                    "warning: failed to read card catalog {}: {error}",
                    warm.inner.cards_json.display()
                );
            }
        });
        index
    }

    /// Returns a cheap shared handle to the card details; parse failures are
    /// not cached forever, so a later lookup retries the file.
    pub fn lookup(&self, name: &str) -> Result<Option<Arc<CardDetailsDto>>, CardIndexError> {
        let entries = self.entries()?;
        Ok(entries.get(&normalize_name(name)).cloned())
    }

    fn entries(&self) -> Result<Arc<HashMap<String, Arc<CardDetailsDto>>>, CardIndexError> {
        if let Some(entries) = self.ready_entries() {
            return Ok(entries);
        }
        // Parse/build outside both the state lock and the read path; concurrent
        // callers wait for one builder instead of each parsing the file.
        let _build_guard = self.inner.build_lock.lock();
        if let Some(entries) = self.ready_entries() {
            return Ok(entries);
        }
        match build_index(&self.inner.cards_json) {
            Ok(entries) => {
                let entries = Arc::new(entries);
                *self.inner.state.write() = CardIndexState::Ready(entries.clone());
                Ok(entries)
            }
            Err(error) => Err(error),
        }
    }

    fn ready_entries(&self) -> Option<Arc<HashMap<String, Arc<CardDetailsDto>>>> {
        let state = self.inner.state.read();
        match &*state {
            CardIndexState::Ready(entries) => Some(entries.clone()),
            CardIndexState::Unloaded => None,
        }
    }
}

#[derive(Default, Deserialize)]
struct RawImageUris {
    #[serde(default)]
    small: Option<String>,
    #[serde(default)]
    normal: Option<String>,
}

#[derive(Default, Deserialize)]
struct RawCardFace {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    mana_cost: Option<String>,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    oracle_text: Option<String>,
    #[serde(default)]
    image_uris: Option<RawImageUris>,
}

#[derive(Default, Deserialize)]
struct RawCard {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    oracle_id: Option<String>,
    #[serde(default)]
    mana_cost: Option<String>,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    oracle_text: Option<String>,
    #[serde(default)]
    color_identity: Vec<String>,
    #[serde(default)]
    power: Option<String>,
    #[serde(default)]
    toughness: Option<String>,
    #[serde(default)]
    image_uris: Option<RawImageUris>,
    #[serde(default)]
    card_faces: Vec<RawCardFace>,
    #[serde(default)]
    games: Vec<String>,
    #[serde(default)]
    layout: Option<String>,
}

struct RawCardArrayVisitor<'a>(&'a mut dyn FnMut(&RawCard));

impl<'de> Visitor<'de> for RawCardArrayVisitor<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut Formatter<'_>) -> fmt::Result { formatter.write_str("a JSON array of cards") }

    fn visit_seq<A>(self, mut seq: A) -> Result<(), A::Error>
    where
        A: SeqAccess<'de>,
    {
        while let Some(card) = seq.next_element::<RawCard>()? {
            (self.0)(&card);
        }
        Ok(())
    }
}

fn build_index(path: &Path) -> Result<HashMap<String, Arc<CardDetailsDto>>, CardIndexError> {
    let file = File::open(path).map_err(|error| CardIndexError(format!("open {}: {error}", path.display())))?;
    let mut entries: HashMap<String, (u8, Arc<CardDetailsDto>)> = HashMap::new();
    let mut visit = |card: &RawCard| {
        if card.layout.as_deref() == Some("art_series") {
            return;
        }
        let Some(details) = card_details(card).map(Arc::new) else {
            return;
        };
        let score = (if card_has_game(card, "paper") { 2 } else { 0 }) + u8::from(has_image(card));
        for (key, priority) in lookup_keys(&details) {
            let candidate_score = score + priority * 10;
            match entries.get(&key) {
                Some((existing_score, _)) if *existing_score >= candidate_score => {}
                _ => {
                    entries.insert(key, (candidate_score, details.clone()));
                }
            }
        }
    };
    let mut deserializer = serde_json::Deserializer::from_reader(BufReader::new(file));
    Deserializer::deserialize_seq(&mut deserializer, RawCardArrayVisitor(&mut visit))
        .map_err(|error| CardIndexError(format!("parse {}: {error}", path.display())))?;
    deserializer
        .end()
        .map_err(|error| CardIndexError(format!("parse {}: {error}", path.display())))?;
    Ok(entries.into_iter().map(|(key, (_, details))| (key, details)).collect())
}

fn card_details(card: &RawCard) -> Option<CardDetailsDto> {
    let name = card.name.as_deref()?.trim();
    if name.is_empty() {
        return None;
    }
    let faces: Vec<CardFaceDto> = card.card_faces.iter().filter_map(face_details).collect();
    let (image_uri_small, image_uri_normal) = card_image_uris(card, &faces);
    let type_line = card
        .type_line
        .clone()
        .or_else(|| faces.first().and_then(|face| face.type_line.clone()))
        .unwrap_or_default();
    let mana_cost = card
        .mana_cost
        .clone()
        .or_else(|| faces.first().and_then(|face| face.mana_cost.clone()));
    let oracle_text = card.oracle_text.clone().or_else(|| {
        let joined = faces
            .iter()
            .filter_map(|face| face.oracle_text.as_deref())
            .collect::<Vec<_>>()
            .join("\n\n");
        (!joined.is_empty()).then_some(joined)
    });
    Some(CardDetailsDto {
        name: name.to_owned(),
        oracle_id: card.oracle_id.clone(),
        mana_cost,
        type_line,
        oracle_text,
        color_identity: card.color_identity.clone(),
        power: card.power.clone(),
        toughness: card.toughness.clone(),
        image_uri_small,
        image_uri_normal,
        card_faces: faces,
    })
}

fn face_details(face: &RawCardFace) -> Option<CardFaceDto> {
    let name = face.name.clone()?;
    let (image_uri_small, image_uri_normal) = image_uris(face.image_uris.as_ref());
    Some(CardFaceDto {
        name,
        mana_cost: face.mana_cost.clone(),
        type_line: face.type_line.clone(),
        oracle_text: face.oracle_text.clone(),
        image_uri_small,
        image_uri_normal,
    })
}

fn card_image_uris(card: &RawCard, faces: &[CardFaceDto]) -> (Option<String>, Option<String>) {
    let own = image_uris(card.image_uris.as_ref());
    if own.0.is_some() || own.1.is_some() {
        return own;
    }
    faces
        .first()
        .map(|face| (face.image_uri_small.clone(), face.image_uri_normal.clone()))
        .unwrap_or((None, None))
}

fn image_uris(uris: Option<&RawImageUris>) -> (Option<String>, Option<String>) {
    let Some(uris) = uris else {
        return (None, None);
    };
    (uris.small.clone(), uris.normal.clone())
}

fn has_image(card: &RawCard) -> bool {
    let own = |uris: &RawImageUris| uris.small.is_some() || uris.normal.is_some();
    card.image_uris.as_ref().is_some_and(own)
        || card.card_faces.iter().any(|face| {
            face.image_uris
                .as_ref()
                .is_some_and(|uris| uris.small.is_some() || uris.normal.is_some())
        })
}

fn card_has_game(card: &RawCard, game: &str) -> bool { card.games.iter().any(|value| value == game) }

fn lookup_keys(details: &CardDetailsDto) -> Vec<(String, u8)> {
    let exact = normalize_name(&details.name);
    let mut keys: HashMap<String, u8> = HashMap::new();
    keys.insert(exact, 2);
    if let Some((front, _)) = details.name.split_once(" // ") {
        keys.entry(normalize_name(front)).or_insert(1);
    }
    for face in &details.card_faces {
        keys.entry(normalize_name(&face.name)).or_insert(1);
    }
    keys.into_iter().filter(|(key, _)| !key.is_empty()).collect()
}

fn normalize_name(name: &str) -> String {
    let mut normalized = String::with_capacity(name.len());
    for word in name.split_whitespace() {
        if !normalized.is_empty() {
            normalized.push(' ');
        }
        normalized.extend(word.chars().flat_map(char::to_lowercase));
    }
    normalized
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn failed_index_build_is_retryable_and_lookup_borrows_by_arc() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("agent-knights-cards-{}-{nanos}.json", std::process::id()));
        let index = CardIndex::new(path.clone());
        assert!(index.lookup("Lightning Bolt").is_err());
        std::fs::write(
            &path,
            r#"[{"name":"Lightning Bolt","mana_cost":"{R}","type_line":"Instant","oracle_text":"Deal 3","games":["paper"],"image_uris":{"small":"s","normal":"n"}}]"#,
        )
        .unwrap();
        let found = index.lookup("  lightning   bolt ").unwrap().expect("card found after retry");
        assert_eq!(found.name, "Lightning Bolt");
        assert_eq!(found.mana_cost.as_deref(), Some("{R}"));
        let _ = std::fs::remove_file(path);
    }
}
