use std::{
    collections::HashMap,
    fmt::{self, Formatter},
    fs::File,
    io::BufReader,
    path::PathBuf,
    sync::Arc,
};

use parking_lot::Mutex;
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

#[derive(Clone)]
pub struct CardIndex {
    inner: Arc<CardIndexInner>,
}

struct CardIndexInner {
    cards_json: PathBuf,
    entries: Mutex<Option<Arc<HashMap<String, CardDetailsDto>>>>,
}

impl CardIndex {
    pub fn new(cards_json: PathBuf) -> Self {
        let index = Self {
            inner: Arc::new(CardIndexInner {
                cards_json,
                entries: Mutex::new(None),
            }),
        };
        let warm = index.clone();
        std::thread::spawn(move || {
            warm.entries();
        });
        index
    }

    pub fn lookup(&self, name: &str) -> Option<CardDetailsDto> {
        let entries = self.entries();
        entries.get(&normalize_name(name)).cloned()
    }

    fn entries(&self) -> Arc<HashMap<String, CardDetailsDto>> {
        let mut guard = self.inner.entries.lock();
        if let Some(entries) = guard.as_ref() {
            return entries.clone();
        }
        let entries = match build_index(&self.inner.cards_json) {
            Ok(entries) => Arc::new(entries),
            Err(error) => {
                eprintln!(
                    "warning: failed to read card catalog {}: {error}",
                    self.inner.cards_json.display()
                );
                Arc::new(HashMap::new())
            }
        };
        *guard = Some(entries.clone());
        entries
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

fn build_index(path: &PathBuf) -> Result<HashMap<String, CardDetailsDto>, String> {
    let file = File::open(path).map_err(|error| format!("open {}: {error}", path.display()))?;
    let mut entries: HashMap<String, (u8, CardDetailsDto)> = HashMap::new();
    let mut visit = |card: &RawCard| {
        if card.layout.as_deref() == Some("art_series") {
            return;
        }
        let Some(details) = card_details(card) else {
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
        .map_err(|error| format!("parse {}: {error}", path.display()))?;
    deserializer
        .end()
        .map_err(|error| format!("parse {}: {error}", path.display()))?;
    Ok(entries.into_iter().map(|(key, (_, details))| (key, details)).collect())
}

fn card_details(card: &RawCard) -> Option<CardDetailsDto> {
    let name = card.name.as_deref()?.trim();
    if name.is_empty() {
        return None;
    }
    let faces: Vec<CardFaceDto> = card.card_faces.iter().filter_map(face_details).collect();
    let (image_uri_small, image_uri_normal) = raw_image_uris(card.image_uris.as_ref()).unwrap_or_else(|| {
        faces
            .first()
            .map(|face| (face.image_uri_small.clone(), face.image_uri_normal.clone()))
            .unwrap_or((None, None))
    });
    let type_line = card
        .type_line
        .clone()
        .or_else(|| faces.first().and_then(|face| face.type_line.clone()))
        .unwrap_or_default();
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
        mana_cost: card.mana_cost.clone(),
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
    let (image_uri_small, image_uri_normal) = raw_image_uris(face.image_uris.as_ref()).unwrap_or((None, None));
    Some(CardFaceDto {
        name,
        mana_cost: face.mana_cost.clone(),
        type_line: face.type_line.clone(),
        oracle_text: face.oracle_text.clone(),
        image_uri_small,
        image_uri_normal,
    })
}

fn raw_image_uris(uris: Option<&RawImageUris>) -> Option<(Option<String>, Option<String>)> {
    let uris = uris?;
    Some((uris.small.clone(), uris.normal.clone()))
}

fn has_image(card: &RawCard) -> bool {
    card.image_uris
        .as_ref()
        .is_some_and(|uris| uris.small.is_some() || uris.normal.is_some())
        || card
            .card_faces
            .iter()
            .any(|face| face.image_uris.as_ref().is_some_and(|uris| uris.small.is_some()))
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

fn normalize_name(name: &str) -> String { name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase() }
