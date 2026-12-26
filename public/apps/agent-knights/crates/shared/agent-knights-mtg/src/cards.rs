//! Shared Scryfall oracle card index: exact-name lookup for the web adapter and
//! filtered card search for agents.

use std::{
    collections::{BTreeMap, HashMap},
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

/// Default page size for `search_cards`.
pub const CARD_SEARCH_DEFAULT_LIMIT: usize = 20;
/// Maximum page size for `search_cards`; larger requests are clamped.
pub const CARD_SEARCH_MAX_LIMIT: usize = 50;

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

#[derive(Clone, Debug, Default)]
pub struct CardSearchQuery {
    pub query: Option<String>,
    pub name: Option<String>,
    pub oracle_text: Option<String>,
    pub type_line: Option<String>,
    pub colors: Vec<String>,
    pub color_identity: Vec<String>,
    pub mana_value_min: Option<f64>,
    pub mana_value_max: Option<f64>,
    pub format: Option<String>,
    pub limit: usize,
    pub offset: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct CardSearchResponse {
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
    pub cards: Vec<CardSearchCardDto>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CardSearchCardDto {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana_cost: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana_value: Option<f64>,
    pub type_line: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oracle_text: Option<String>,
    pub color_identity: Vec<String>,
    pub colors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toughness: Option<String>,
    pub keywords: Vec<String>,
    pub legalities: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub card_faces: Vec<CardSearchFaceDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oracle_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CardSearchFaceDto {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana_cost: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oracle_text: Option<String>,
}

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
    Ready(Arc<CardIndexEntries>),
}

struct CardIndexEntries {
    by_name: HashMap<String, Arc<IndexedCard>>,
    cards: Vec<Arc<IndexedCard>>,
}

struct IndexedCard {
    details: Arc<CardDetailsDto>,
    name_lower: String,
    oracle_lower: String,
    type_lower: String,
    mana_value: Option<f64>,
    colors: Vec<String>,
    keywords: Vec<String>,
    legalities: BTreeMap<String, String>,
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
        Ok(entries.by_name.get(&normalize_name(name)).map(|card| card.details.clone()))
    }

    /// Searches the local Scryfall oracle snapshot. `limit` is clamped to
    /// [`CARD_SEARCH_MAX_LIMIT`]; callers validate filters before searching.
    pub fn search(&self, query: &CardSearchQuery) -> Result<CardSearchResponse, CardIndexError> {
        let entries = self.entries()?;
        let text = cleaned_lower(query.query.as_deref());
        let name = cleaned_lower(query.name.as_deref());
        let oracle = cleaned_lower(query.oracle_text.as_deref());
        let type_line = cleaned_lower(query.type_line.as_deref());
        let format = cleaned_lower(query.format.as_deref());
        let colors = normalize_colors(&query.colors);
        let color_identity = normalize_colors(&query.color_identity);

        let mut matches: Vec<Arc<IndexedCard>> = entries
            .cards
            .iter()
            .filter(|card| {
                card_matches(
                    card,
                    &CardFilters {
                        text: text.as_deref(),
                        name: name.as_deref(),
                        oracle: oracle.as_deref(),
                        type_line: type_line.as_deref(),
                        format: format.as_deref(),
                        colors: &colors,
                        color_identity: &color_identity,
                        mana_value_min: query.mana_value_min,
                        mana_value_max: query.mana_value_max,
                    },
                )
            })
            .cloned()
            .collect();

        // A bare name lookup ranks exact name/face matches first, then substring matches.
        if let Some(target) = name.as_deref().filter(|_| is_name_only_query(query)) {
            let (exact, rest): (Vec<Arc<IndexedCard>>, Vec<Arc<IndexedCard>>) =
                matches.into_iter().partition(|card| card.matches_exact_name(target));
            matches = exact;
            matches.extend(rest);
        }

        let total = matches.len();
        let offset = query.offset.min(total);
        let limit = query.limit.clamp(1, CARD_SEARCH_MAX_LIMIT);
        let cards: Vec<CardSearchCardDto> = matches
            .iter()
            .skip(offset)
            .take(limit)
            .map(|card| card.search_dto())
            .collect();
        let next = offset + cards.len();
        Ok(CardSearchResponse {
            total,
            offset,
            limit,
            next_offset: (next < total).then_some(next),
            cards,
        })
    }

    fn entries(&self) -> Result<Arc<CardIndexEntries>, CardIndexError> {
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

    fn ready_entries(&self) -> Option<Arc<CardIndexEntries>> {
        let state = self.inner.state.read();
        match &*state {
            CardIndexState::Ready(entries) => Some(entries.clone()),
            CardIndexState::Unloaded => None,
        }
    }
}

struct CardFilters<'a> {
    text: Option<&'a str>,
    name: Option<&'a str>,
    oracle: Option<&'a str>,
    type_line: Option<&'a str>,
    format: Option<&'a str>,
    colors: &'a [String],
    color_identity: &'a [String],
    mana_value_min: Option<f64>,
    mana_value_max: Option<f64>,
}

fn card_matches(card: &IndexedCard, filters: &CardFilters<'_>) -> bool {
    if let Some(text) = filters.text {
        let matched = card.name_lower.contains(text) || card.oracle_lower.contains(text) || card.type_lower.contains(text);
        if !matched {
            return false;
        }
    }
    if let Some(name) = filters.name
        && !card.name_lower.contains(name)
    {
        return false;
    }
    if let Some(oracle) = filters.oracle
        && !card.oracle_lower.contains(oracle)
    {
        return false;
    }
    if let Some(type_line) = filters.type_line
        && !card.type_lower.contains(type_line)
    {
        return false;
    }
    if !filters.colors.is_empty() && !is_within_colors(&card.colors, filters.colors) {
        return false;
    }
    if !filters.color_identity.is_empty() && !is_within_colors(&card.details.color_identity, filters.color_identity) {
        return false;
    }
    if filters.mana_value_min.is_some() || filters.mana_value_max.is_some() {
        let Some(value) = card.mana_value else {
            return false;
        };
        if filters.mana_value_min.is_some_and(|min| value < min) {
            return false;
        }
        if filters.mana_value_max.is_some_and(|max| value > max) {
            return false;
        }
    }
    if let Some(format) = filters.format
        && !card.is_playable_in(format)
    {
        return false;
    }
    true
}

fn is_within_colors(card_colors: &[String], requested: &[String]) -> bool {
    card_colors
        .iter()
        .all(|color| requested.iter().any(|wanted| wanted.eq_ignore_ascii_case(color)))
}

fn is_name_only_query(query: &CardSearchQuery) -> bool {
    query.name.is_some()
        && query.query.is_none()
        && query.oracle_text.is_none()
        && query.type_line.is_none()
        && query.colors.is_empty()
        && query.color_identity.is_empty()
        && query.mana_value_min.is_none()
        && query.mana_value_max.is_none()
        && query.format.is_none()
}

impl IndexedCard {
    fn new(details: Arc<CardDetailsDto>, raw: &RawCard) -> Self {
        let mut oracle_parts = Vec::new();
        if let Some(text) = &details.oracle_text {
            oracle_parts.push(text.clone());
        }
        for face in &details.card_faces {
            if let Some(text) = &face.oracle_text {
                oracle_parts.push(text.clone());
            }
        }
        let mut type_parts = vec![details.type_line.clone()];
        for face in &details.card_faces {
            if let Some(type_line) = &face.type_line {
                type_parts.push(type_line.clone());
            }
        }
        Self {
            name_lower: normalize_name(&details.name),
            oracle_lower: normalize_name(&oracle_parts.join(" ")),
            type_lower: normalize_name(&type_parts.join(" ")),
            mana_value: raw.cmc,
            colors: normalize_colors(&raw.colors),
            keywords: raw.keywords.clone(),
            legalities: raw.legalities.clone(),
            details,
        }
    }

    fn identity_key(&self) -> String {
        self.details
            .oracle_id
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| self.name_lower.clone())
    }

    fn matches_exact_name(&self, target: &str) -> bool {
        if self.name_lower == target {
            return true;
        }
        if let Some((front, _)) = self.name_lower.split_once(" // ")
            && front == target
        {
            return true;
        }
        self.details
            .card_faces
            .iter()
            .any(|face| normalize_name(&face.name) == target)
    }

    fn is_playable_in(&self, format: &str) -> bool {
        self.legalities
            .get(format)
            .is_some_and(|status| status == "legal" || status == "restricted")
    }

    fn search_dto(&self) -> CardSearchCardDto {
        CardSearchCardDto {
            name: self.details.name.clone(),
            mana_cost: self.details.mana_cost.clone(),
            mana_value: self.mana_value,
            type_line: self.details.type_line.clone(),
            oracle_text: self.details.oracle_text.clone(),
            color_identity: self.details.color_identity.clone(),
            colors: self.colors.clone(),
            power: self.details.power.clone(),
            toughness: self.details.toughness.clone(),
            keywords: self.keywords.clone(),
            legalities: self
                .legalities
                .iter()
                .filter(|(_, status)| status.as_str() == "legal" || status.as_str() == "restricted")
                .map(|(format, status)| (format.clone(), status.clone()))
                .collect(),
            card_faces: self
                .details
                .card_faces
                .iter()
                .map(|face| CardSearchFaceDto {
                    name: face.name.clone(),
                    mana_cost: face.mana_cost.clone(),
                    type_line: face.type_line.clone(),
                    oracle_text: face.oracle_text.clone(),
                })
                .collect(),
            oracle_id: self.details.oracle_id.clone(),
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
    cmc: Option<f64>,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    oracle_text: Option<String>,
    #[serde(default)]
    colors: Vec<String>,
    #[serde(default)]
    color_identity: Vec<String>,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    legalities: BTreeMap<String, String>,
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

fn build_index(path: &Path) -> Result<CardIndexEntries, CardIndexError> {
    let file = File::open(path).map_err(|error| CardIndexError(format!("open {}: {error}", path.display())))?;
    let mut by_name: HashMap<String, (u8, Arc<IndexedCard>)> = HashMap::new();
    let mut by_identity: HashMap<String, (u8, Arc<IndexedCard>)> = HashMap::new();
    let mut visit = |card: &RawCard| {
        if card.layout.as_deref() == Some("art_series") {
            return;
        }
        let Some(details) = card_details(card).map(Arc::new) else {
            return;
        };
        let score = (if card_has_game(card, "paper") { 2 } else { 0 }) + u8::from(has_image(card));
        let indexed = Arc::new(IndexedCard::new(details, card));
        for (key, priority) in lookup_keys(&indexed.details) {
            let candidate_score = score + priority * 10;
            match by_name.get(&key) {
                Some((existing_score, _)) if *existing_score >= candidate_score => {}
                _ => {
                    by_name.insert(key, (candidate_score, indexed.clone()));
                }
            }
        }
        let identity = indexed.identity_key();
        match by_identity.get(&identity) {
            Some((existing_score, _)) if *existing_score >= score => {}
            _ => {
                by_identity.insert(identity, (score, indexed));
            }
        }
    };
    let mut deserializer = serde_json::Deserializer::from_reader(BufReader::new(file));
    Deserializer::deserialize_seq(&mut deserializer, RawCardArrayVisitor(&mut visit))
        .map_err(|error| CardIndexError(format!("parse {}: {error}", path.display())))?;
    deserializer
        .end()
        .map_err(|error| CardIndexError(format!("parse {}: {error}", path.display())))?;
    let mut cards: Vec<Arc<IndexedCard>> = by_identity.into_values().map(|(_, card)| card).collect();
    cards.sort_by(|left, right| {
        left.name_lower
            .cmp(&right.name_lower)
            .then_with(|| left.details.oracle_id.cmp(&right.details.oracle_id))
    });
    Ok(CardIndexEntries {
        by_name: by_name.into_iter().map(|(key, (_, card))| (key, card)).collect(),
        cards,
    })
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

fn cleaned_lower(value: Option<&str>) -> Option<String> { value.map(normalize_name).filter(|normalized| !normalized.is_empty()) }

fn normalize_colors(colors: &[String]) -> Vec<String> {
    let mut normalized = Vec::new();
    for color in colors {
        let color = color.trim().to_ascii_uppercase();
        if !color.is_empty() && !normalized.contains(&color) {
            normalized.push(color);
        }
    }
    normalized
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
    use std::{
        sync::atomic::{AtomicU64, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;

    static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn search_fixture() -> CardIndex {
        CardIndex::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cards_search.json"))
    }

    fn temp_cards(contents: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let counter = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("agent-knights-cards-{}-{nanos}-{counter}.json", std::process::id()));
        std::fs::write(&path, contents).unwrap();
        path
    }

    fn name_query(name: &str) -> CardSearchQuery {
        CardSearchQuery {
            name: Some(name.to_owned()),
            limit: CARD_SEARCH_DEFAULT_LIMIT,
            ..Default::default()
        }
    }

    #[test]
    fn failed_index_build_is_retryable_and_lookup_borrows_by_arc() {
        let path = temp_cards("");
        std::fs::remove_file(&path).unwrap();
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

    #[test]
    fn name_and_face_matching_ranks_exact_names_first() {
        let path = temp_cards(
            r#"[
                {"name":"Lightning Bolt","mana_cost":"{R}","type_line":"Instant","oracle_text":"Deal 3","cmc":1},
                {"name":"Bolt","mana_cost":"{R}","type_line":"Instant","oracle_text":"Deal 1","cmc":1}
            ]"#,
        );
        let index = CardIndex::new(path.clone());
        let response = index.search(&name_query("bolt")).unwrap();
        assert_eq!(response.total, 2);
        assert_eq!(response.cards[0].name, "Bolt");
        assert_eq!(response.cards[1].name, "Lightning Bolt");
        let _ = std::fs::remove_file(path);

        let fixture = search_fixture();
        let delver = fixture.lookup("Insectile Aberration").unwrap().expect("face-name lookup");
        assert_eq!(delver.name, "Delver of Secrets // Insectile Aberration");
        let response = fixture.search(&name_query("insectile aberration")).unwrap();
        assert_eq!(response.total, 1);
        assert_eq!(response.cards[0].name, "Delver of Secrets // Insectile Aberration");
    }

    #[test]
    fn search_matches_text_type_colors_identity_mana_and_format() {
        let index = search_fixture();

        let text = index
            .search(&CardSearchQuery {
                query: Some("damage".to_owned()),
                limit: CARD_SEARCH_DEFAULT_LIMIT,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(text.total, 1);
        assert_eq!(text.cards[0].name, "Lightning Bolt");

        let face_text = index
            .search(&CardSearchQuery {
                oracle_text: Some("transform".to_owned()),
                limit: CARD_SEARCH_DEFAULT_LIMIT,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(face_text.cards[0].name, "Delver of Secrets // Insectile Aberration");

        let creatures = index
            .search(&CardSearchQuery {
                type_line: Some("creature".to_owned()),
                limit: CARD_SEARCH_DEFAULT_LIMIT,
                ..Default::default()
            })
            .unwrap();
        let names: Vec<&str> = creatures.cards.iter().map(|card| card.name.as_str()).collect();
        assert!(names.contains(&"Delver of Secrets // Insectile Aberration"));
        assert!(names.contains(&"Llanowar Elves"));
        assert!(names.contains(&"Kozilek, Butcher of Truth"));
        assert!(!names.contains(&"Lightning Bolt"));

        let blue = index
            .search(&CardSearchQuery {
                colors: vec!["u".to_owned()],
                limit: CARD_SEARCH_DEFAULT_LIMIT,
                ..Default::default()
            })
            .unwrap();
        let names: Vec<&str> = blue.cards.iter().map(|card| card.name.as_str()).collect();
        assert!(names.contains(&"Counterspell"));
        assert!(names.contains(&"Delver of Secrets // Insectile Aberration"));
        // Colorless cards are within every requested color set.
        assert!(names.contains(&"Sol Ring"));
        assert!(!names.contains(&"Lightning Bolt"));

        let wu_identity = index
            .search(&CardSearchQuery {
                color_identity: vec!["W".to_owned(), "U".to_owned()],
                limit: CARD_SEARCH_DEFAULT_LIMIT,
                ..Default::default()
            })
            .unwrap();
        let names: Vec<&str> = wu_identity.cards.iter().map(|card| card.name.as_str()).collect();
        assert!(names.contains(&"Sphinx's Revelation"));
        assert!(names.contains(&"Counterspell"));
        assert!(!names.contains(&"Rampant Growth"));

        let cheap = index
            .search(&CardSearchQuery {
                mana_value_min: Some(1.0),
                mana_value_max: Some(2.0),
                limit: CARD_SEARCH_DEFAULT_LIMIT,
                ..Default::default()
            })
            .unwrap();
        let names: Vec<&str> = cheap.cards.iter().map(|card| card.name.as_str()).collect();
        assert!(names.contains(&"Lightning Bolt"));
        assert!(names.contains(&"Rampant Growth"));
        assert!(!names.contains(&"Kozilek, Butcher of Truth"));

        let commander = index
            .search(&CardSearchQuery {
                format: Some("commander".to_owned()),
                limit: CARD_SEARCH_DEFAULT_LIMIT,
                ..Default::default()
            })
            .unwrap();
        let names: Vec<&str> = commander.cards.iter().map(|card| card.name.as_str()).collect();
        assert!(names.contains(&"Sol Ring"));
        assert!(!names.contains(&"Black Lotus"));

        // Restricted still counts as playable (Vintage restriction on Sol Ring).
        let vintage = index
            .search(&CardSearchQuery {
                name: Some("sol ring".to_owned()),
                format: Some("vintage".to_owned()),
                limit: CARD_SEARCH_DEFAULT_LIMIT,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(vintage.total, 1);
        assert_eq!(
            vintage.cards[0].legalities.get("vintage").map(String::as_str),
            Some("restricted")
        );
        assert!(vintage.cards[0].legalities.get("commander").is_some());
        assert!(vintage.cards[0].legalities.get("legacy").is_none());
    }

    #[test]
    fn search_paginates_and_returns_empty_results() {
        let index = search_fixture();
        let first = index
            .search(&CardSearchQuery {
                type_line: Some("creature".to_owned()),
                limit: 1,
                offset: 0,
                ..Default::default()
            })
            .unwrap();
        assert!(first.total > 1);
        assert_eq!(first.cards.len(), 1);
        assert_eq!(first.limit, 1);
        assert_eq!(first.next_offset, Some(1));

        let capped = index
            .search(&CardSearchQuery {
                type_line: Some("creature".to_owned()),
                limit: 500,
                offset: 0,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(capped.limit, CARD_SEARCH_MAX_LIMIT);

        let last = index
            .search(&CardSearchQuery {
                type_line: Some("creature".to_owned()),
                limit: 1,
                offset: first.total - 1,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(last.cards.len(), 1);
        assert_eq!(last.next_offset, None);

        let missing = index.search(&name_query("no such card")).unwrap();
        assert_eq!(missing.total, 0);
        assert!(missing.cards.is_empty());
        assert_eq!(missing.next_offset, None);
    }
}
