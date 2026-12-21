//! Resolve actual Magic card art references for canon cards.
//!
//! Local catalog: Scryfall `oracle_cards` JSON (203 MB in this repo); streamed
//! so we only retain wanted names. Online: query Scryfall printings preferring
//! in-universe printings (`-is:ub`), falling back to local data when offline.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::{self, Formatter},
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    time::Duration,
};

use agent_knights_artifacts::{CanonLedger, CardArtReference};
use anyhow::{Context, Result};
use serde::{
    Deserialize, Deserializer,
    de::{SeqAccess, Visitor},
};

const SCRYFALL_USER_AGENT: &str = "AgentKnightsManga/0.1 (+https://agentknights.btarr.xyz)";
const SCRYFALL_REQUEST_GAP: Duration = Duration::from_millis(180);

/// Known Universes Beyond / crossover set codes so the offline heuristic can
/// avoid marking those printings as in-universe.
const NON_PLAYABLE_LAYOUTS: &[&str] = &["token", "art_series", "emblem", "planar", "scheme", "vanguard"];

const UNIVERSES_BEYOND_SETS: &[&str] = &[
    "40k", "ltr", "ltc", "who", "pip", "acr", "fin", "fic", "fca", "fdc", "tmt", "tmc", "tla", "tle", "trc", "msc", "hoc",
];

const SPECIAL_SET_TYPES: &[&str] = &[
    "token",
    "funny",
    "memorabilia",
    "alchemy",
    "box",
    "promo",
    "minigame",
    "vanguard",
    "planechase",
    "archenemy",
    "masterpiece",
    "arsenal",
    "treasure_chest",
];

#[derive(Clone, Debug, Default)]
pub struct CardReferenceOptions {
    /// Optional local Scryfall oracle-cards JSON catalog path.
    pub cards_json: Option<PathBuf>,
    /// Query Scryfall for the preferred in-universe printing when possible.
    pub fetch_in_universe: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct RawImageUris {
    #[serde(default)]
    normal: Option<String>,
    #[serde(default)]
    art_crop: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct RawFace {
    #[serde(default)]
    mana_cost: Option<String>,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    image_uris: Option<RawImageUris>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct RawCard {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    oracle_id: Option<String>,
    #[serde(default)]
    set: Option<String>,
    #[serde(default)]
    set_name: Option<String>,
    #[serde(default)]
    set_type: Option<String>,
    #[serde(default)]
    collector_number: Option<String>,
    #[serde(default)]
    released_at: Option<String>,
    #[serde(default)]
    artist: Option<String>,
    #[serde(default)]
    mana_cost: Option<String>,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    color_identity: Vec<String>,
    #[serde(default)]
    games: Vec<String>,
    #[serde(default)]
    digital: bool,
    #[serde(default)]
    layout: Option<String>,
    #[serde(default)]
    image_uris: Option<RawImageUris>,
    #[serde(default)]
    card_faces: Vec<RawFace>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct ScryfallSearchResponse {
    #[serde(default)]
    data: Vec<RawCard>,
}

#[derive(Clone, Debug)]
struct Candidate {
    name: String,
    oracle_id: Option<String>,
    set: String,
    set_name: String,
    set_type: String,
    collector_number: Option<String>,
    released_at: Option<String>,
    artist: Option<String>,
    mana_cost: Option<String>,
    type_line: Option<String>,
    color_identity: Vec<String>,
    image_uri_normal: Option<String>,
    image_uri_art_crop: Option<String>,
    in_universe: bool,
    paper: bool,
    digital: bool,
    layout: Option<String>,
}

impl Candidate {
    fn into_reference(self) -> CardArtReference {
        CardArtReference {
            name: self.name,
            oracle_id: self.oracle_id,
            set: self.set,
            set_name: self.set_name,
            collector_number: self.collector_number,
            released_at: self.released_at,
            artist: self.artist,
            mana_cost: self.mana_cost,
            type_line: self.type_line,
            color_identity: self.color_identity,
            image_uri_normal: self.image_uri_normal,
            image_uri_art_crop: self.image_uri_art_crop,
            in_universe: self.in_universe,
        }
    }
}

/// Resolve unique canon card/commander names into actual Magic card art
/// references, preferring in-universe printings when available.
pub fn resolve_card_references(canon: &CanonLedger, options: &CardReferenceOptions) -> Result<Vec<CardArtReference>> {
    let wanted = collect_wanted_names(canon);
    if wanted.is_empty() {
        return Ok(Vec::new());
    }

    let local = match options.cards_json.as_deref() {
        Some(path) => {
            load_local_candidates(path, &wanted).with_context(|| format!("load local card catalog {}", path.display()))?
        }
        None => BTreeMap::new(),
    };

    let mut resolved = Vec::new();
    let mut online_attempted = false;
    if options.fetch_in_universe {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok();
        let client = reqwest::Client::builder()
            .user_agent(SCRYFALL_USER_AGENT)
            .timeout(Duration::from_secs(10))
            .build()
            .ok();
        if let (Some(runtime), Some(client)) = (runtime, client) {
            online_attempted = true;
            resolved = runtime.block_on(async {
                let mut out = Vec::new();
                for (normalized, display_name) in &wanted {
                    let local_best = local
                        .get(normalized)
                        .and_then(|candidates| best_candidate(candidates.clone()));
                    let candidate = if local_best.as_ref().is_some_and(|candidate| candidate.in_universe) {
                        local_best
                    } else {
                        resolve_online_or_local(&client, display_name, local_best.clone(), &local, normalized)
                            .await
                            .or(local_best)
                    };
                    if let Some(candidate) = candidate {
                        out.push(candidate.into_reference());
                    }
                }
                out
            });
        }
    }

    if !online_attempted {
        for (normalized, display_name) in &wanted {
            if let Some(candidates) = local.get(normalized)
                && let Some(mut candidate) = best_candidate(candidates.clone())
            {
                candidate.name = display_name.clone();
                resolved.push(candidate.into_reference());
            }
        }
    }
    resolved.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(resolved)
}

fn collect_wanted_names(canon: &CanonLedger) -> BTreeMap<String, String> {
    let mut wanted = BTreeMap::new();
    let mut add = |name: &str| {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let key = normalize_name(trimmed);
        wanted.entry(key).or_insert_with(|| trimmed.to_owned());
    };
    for seat in &canon.seats {
        add(&seat.commander);
    }
    for beat in &canon.beats {
        for card in &beat.cards {
            add(card);
        }
    }
    // Drop obvious tokens: they are not cards and have no real card art.
    wanted.retain(|_, display| !display.to_ascii_lowercase().ends_with(" token"));
    wanted
}

fn normalize_name(name: &str) -> String {
    let front = name.split("//").next().unwrap_or(name);
    front.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn is_universe_beyond_set(set: &str) -> bool { UNIVERSES_BEYOND_SETS.contains(&set.to_ascii_lowercase().as_str()) }

fn heuristic_in_universe(set: &str, set_name: &str, set_type: &str) -> bool {
    if is_universe_beyond_set(set) {
        return false;
    }
    if set_type == "box" {
        return false;
    }
    !(set_name.to_ascii_lowercase().contains("secret lair")
        || set_name.to_ascii_lowercase().contains("universes beyond")
        || SPECIAL_SET_TYPES.contains(&set_type))
}

fn image_uris(raw: &RawCard) -> (Option<String>, Option<String>) {
    let extract = |uris: &RawImageUris| (uris.normal.clone(), uris.art_crop.clone());
    if let Some(uris) = &raw.image_uris {
        let (normal, art_crop) = extract(uris);
        if normal.is_some() || art_crop.is_some() {
            return (normal, art_crop);
        }
    }
    for face in &raw.card_faces {
        if let Some(uris) = &face.image_uris {
            let (normal, art_crop) = extract(uris);
            if normal.is_some() || art_crop.is_some() {
                return (normal, art_crop);
            }
        }
    }
    (None, None)
}

fn raw_to_candidate(raw: &RawCard, display_name: &str, in_universe_override: Option<bool>) -> Option<Candidate> {
    let set = raw.set.clone()?;
    let set_name = raw.set_name.clone().unwrap_or_else(|| set.clone());
    let set_type = raw.set_type.clone().unwrap_or_default();
    let (image_uri_normal, image_uri_art_crop) = image_uris(raw);
    let in_universe = in_universe_override.unwrap_or_else(|| {
        heuristic_in_universe(&set, &set_name, &set_type) || set_name.eq_ignore_ascii_case("Universes Within")
    });
    Some(Candidate {
        name: display_name.to_owned(),
        oracle_id: raw.oracle_id.clone(),
        set,
        set_name,
        set_type,
        collector_number: raw.collector_number.clone(),
        released_at: raw.released_at.clone(),
        artist: raw.artist.clone(),
        mana_cost: raw
            .mana_cost
            .clone()
            .or_else(|| raw.card_faces.iter().find_map(|face| face.mana_cost.clone())),
        type_line: raw
            .type_line
            .clone()
            .or_else(|| raw.card_faces.iter().find_map(|face| face.type_line.clone())),
        color_identity: raw.color_identity.clone(),
        image_uri_normal,
        image_uri_art_crop,
        in_universe,
        paper: raw.games.iter().any(|game| game == "paper"),
        digital: raw.digital,
        layout: raw.layout.clone(),
    })
}

fn candidate_score(candidate: &Candidate) -> i32 {
    let mut score = 0;
    if candidate.image_uri_normal.is_some() || candidate.image_uri_art_crop.is_some() {
        score += 100;
    }
    if candidate.image_uri_normal.is_some() {
        score += 15;
    }
    if candidate.image_uri_art_crop.is_some() {
        score += 15;
    }
    if candidate.paper {
        score += 20;
    }
    if candidate.digital {
        score -= 30;
    }
    if candidate.in_universe {
        score += 80;
    }
    if candidate
        .layout
        .as_deref()
        .is_some_and(|layout| NON_PLAYABLE_LAYOUTS.contains(&layout))
    {
        score -= 200;
    }
    if SPECIAL_SET_TYPES.contains(&candidate.set_type.as_str()) {
        score -= 80;
    }
    score
}

fn best_candidate(mut candidates: Vec<Candidate>) -> Option<Candidate> {
    if candidates.is_empty() {
        return None;
    }
    let has_images = candidates
        .iter()
        .any(|candidate| candidate.image_uri_normal.is_some() || candidate.image_uri_art_crop.is_some());
    if has_images {
        candidates.retain(|candidate| candidate.image_uri_normal.is_some() || candidate.image_uri_art_crop.is_some());
    }
    candidates.sort_by(|a, b| {
        candidate_score(b)
            .cmp(&candidate_score(a))
            .then_with(|| a.released_at.cmp(&b.released_at))
            .then_with(|| a.set.cmp(&b.set))
            .then_with(|| a.collector_number.cmp(&b.collector_number))
    });
    candidates.into_iter().next()
}

async fn resolve_online_or_local(
    client: &reqwest::Client,
    display_name: &str,
    local_best: Option<Candidate>,
    local: &BTreeMap<String, Vec<Candidate>>,
    normalized: &str,
) -> Option<Candidate> {
    let oracle_id = local_best
        .as_ref()
        .and_then(|candidate| candidate.oracle_id.clone())
        .or_else(|| {
            local
                .get(normalized)
                .and_then(|candidates| candidates.iter().find_map(|candidate| candidate.oracle_id.clone()))
        });
    let (in_universe_query, all_query) = match oracle_id {
        Some(oracle_id) => (format!("oracleid:{oracle_id} -is:ub"), format!("oracleid:{oracle_id}")),
        None => {
            let escaped_name = display_name.replace('"', "\\\"");
            (format!("!\"{escaped_name}\" -is:ub"), format!("!\"{escaped_name}\""))
        }
    };

    let in_universe = fetch_printings(client, &in_universe_query).await;
    tokio::time::sleep(SCRYFALL_REQUEST_GAP).await;
    if let Some(mut candidate) = best_candidate(
        in_universe
            .into_iter()
            .filter_map(|raw| raw_to_candidate(&raw, display_name, Some(true)))
            .collect(),
    ) {
        candidate.name = display_name.to_owned();
        return Some(candidate);
    }

    let all = fetch_printings(client, &all_query).await;
    tokio::time::sleep(SCRYFALL_REQUEST_GAP).await;
    best_candidate(
        all.iter()
            .filter_map(|raw| raw_to_candidate(raw, display_name, None))
            .collect(),
    )
}

async fn fetch_printings(client: &reqwest::Client, query: &str) -> Vec<RawCard> {
    let Ok(mut url) = reqwest::Url::parse("https://api.scryfall.com/cards/search") else {
        return Vec::new();
    };
    url.query_pairs_mut()
        .append_pair("order", "released")
        .append_pair("q", query)
        .append_pair("unique", "prints");
    for attempt in 0..3 {
        let response = match client
            .get(url.clone())
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
        {
            Ok(response) => response,
            Err(_) => return Vec::new(),
        };
        if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            tokio::time::sleep(Duration::from_millis(1_200 * (attempt + 1))).await;
            continue;
        }
        if !response.status().is_success() {
            return Vec::new();
        }
        return match response.json::<ScryfallSearchResponse>().await {
            Ok(search) => search.data,
            Err(_) => Vec::new(),
        };
    }
    Vec::new()
}

fn load_local_candidates(path: &Path, wanted: &BTreeMap<String, String>) -> Result<BTreeMap<String, Vec<Candidate>>> {
    let wanted_keys = wanted.keys().cloned().collect::<BTreeSet<_>>();
    let file = File::open(path).with_context(|| format!("open card catalog {}", path.display()))?;
    let mut out: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();
    let mut deserializer = serde_json::Deserializer::from_reader(BufReader::new(file));
    let visitor = LocalCardVisitor {
        wanted: &wanted_keys,
        wanted_names: wanted,
        out: &mut out,
    };
    deserializer
        .deserialize_seq(visitor)
        .with_context(|| format!("parse card catalog {}", path.display()))?;
    Ok(out)
}

struct LocalCardVisitor<'a> {
    wanted: &'a BTreeSet<String>,
    wanted_names: &'a BTreeMap<String, String>,
    out: &'a mut BTreeMap<String, Vec<Candidate>>,
}

impl<'de> Visitor<'de> for LocalCardVisitor<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut Formatter<'_>) -> fmt::Result { formatter.write_str("an array of Scryfall cards") }

    fn visit_seq<A>(self, mut seq: A) -> Result<(), A::Error>
    where
        A: SeqAccess<'de>,
    {
        while let Some(raw) = seq.next_element::<RawCard>()? {
            let Some(raw_name) = raw.name.as_deref() else {
                continue;
            };
            let normalized = normalize_name(raw_name);
            if !self.wanted.contains(&normalized) {
                continue;
            }
            let display_name = self
                .wanted_names
                .get(&normalized)
                .cloned()
                .unwrap_or_else(|| raw_name.to_owned());
            if let Some(candidate) = raw_to_candidate(&raw, &display_name, None) {
                self.out.entry(normalized).or_default().push(candidate);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use agent_knights_artifacts::{CanonLedger, CanonStats, CutMode, SeatInfo, SourceCapabilities};

    use super::*;

    fn canonical_name_fixture() -> CanonLedger {
        CanonLedger {
            schema: "ak.canon.v1".to_owned(),
            game_id: "game-1".to_owned(),
            cut: CutMode::Table,
            source: "fixture".to_owned(),
            title: "Card Ref Test".to_owned(),
            winner: None,
            final_lives: Vec::new(),
            seats: vec![SeatInfo {
                seat: 0,
                player_name: "Warlord".to_owned(),
                deck_name: "Burn".to_owned(),
                commander: "Blasphemous Act".to_owned(),
                personality: None,
            }],
            capabilities: SourceCapabilities::default(),
            stats: CanonStats::default(),
            beats: Vec::new(),
            messages: Vec::new(),
        }
    }

    #[test]
    fn local_catalog_prefers_in_universe_printing() {
        let dir = std::env::temp_dir().join(format!("ak-card-refs-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cards.json");
        let raw = serde_json::json!([
            {
                "name": "Blasphemous Act",
                "oracle_id": "oid-1",
                "set": "msc",
                "set_name": "Marvel Super Heroes Commander",
                "set_type": "commander",
                "collector_number": "358",
                "released_at": "2026-06-26",
                "artist": "Marvel Artist",
                "color_identity": ["R"],
                "games": ["paper"],
                "image_uris": {"normal": "https://cards.scryfall.io/normal/msc.jpg", "art_crop": "https://cards.scryfall.io/art_crop/msc.jpg"}
            },
            {
                "name": "Blasphemous Act",
                "oracle_id": "oid-1",
                "set": "eoc",
                "set_name": "Edge of Eternities Commander",
                "set_type": "commander",
                "collector_number": "86",
                "released_at": "2025-08-01",
                "artist": "Daarken",
                "color_identity": ["R"],
                "games": ["paper"],
                "image_uris": {"normal": "https://cards.scryfall.io/normal/eoc.jpg", "art_crop": "https://cards.scryfall.io/art_crop/eoc.jpg"}
            }
        ]);
        fs::write(&path, serde_json::to_string(&raw).unwrap()).unwrap();

        let refs = resolve_card_references(
            &canonical_name_fixture(),
            &CardReferenceOptions {
                cards_json: Some(path.clone()),
                fetch_in_universe: false,
            },
        )
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].name, "Blasphemous Act");
        assert_eq!(refs[0].set, "eoc");
        assert!(refs[0].in_universe);
        assert_eq!(refs[0].artist.as_deref(), Some("Daarken"));
    }

    #[test]
    fn missing_local_catalog_is_an_error_not_zero_refs() {
        let result = resolve_card_references(
            &canonical_name_fixture(),
            &CardReferenceOptions {
                cards_json: Some(PathBuf::from("definitely-not-a-catalog.json")),
                fetch_in_universe: false,
            },
        );
        let error = match result {
            Ok(refs) => panic!("expected error, got {} refs", refs.len()),
            Err(error) => error,
        };
        assert!(format!("{error:#}").contains("load local card catalog"), "{error:#}");
    }

    #[test]
    fn normalize_name_uses_front_face() {
        assert_eq!(
            normalize_name("  Kaalia of the Vast // Kaalia of the Vast "),
            "kaalia of the vast"
        );
    }

    #[test]
    fn heuristic_marks_crossovers_outside_in_universe() {
        assert!(!heuristic_in_universe(
            "ltr",
            "The Lord of the Rings: Tales of Middle-earth",
            "draft_innovation"
        ));
        assert!(!heuristic_in_universe("sld", "Secret Lair Drop", "box"));
        assert!(heuristic_in_universe("mkm", "Murders at Karlov Manor", "expansion"));
        assert!(heuristic_in_universe("slx", "Universes Within", "masters"));
    }
}
