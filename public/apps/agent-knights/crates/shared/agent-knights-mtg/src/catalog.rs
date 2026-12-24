use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap},
    fs::File,
    io::BufReader,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{Mutex, RwLock, RwLockReadGuard},
};

use ironsmith::{
    card::LinkedFaceLayout,
    cards::{CardDefinition, CardRegistry},
    color::ColorSet,
};
use ironsmith_card_source::{RegistryCardInput, build_parse_input, face_metadata_lines, normalize_lookup_name, value_to_string};
use serde::{
    Deserializer,
    de::{SeqAccess, Visitor},
};
use serde_json::Value;

use crate::error::{CardCompilationReason, CatalogError, MtgError, MtgResult};

/// How many copies of a card a Commander deck may contain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyLimit {
    Singleton,
    UpTo(u32),
    Unlimited,
}

/// Deck-construction facts derived from the raw card record before compilation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardDeckRules {
    pub copy_limit: CopyLimit,
    /// True when the printed rules text says the card can be your commander (CR 903.3).
    pub can_be_commander: bool,
}

const DEFAULT_DECK_RULES: CardDeckRules = CardDeckRules {
    copy_limit: CopyLimit::Singleton,
    can_be_commander: false,
};

struct CatalogState {
    registry: CardRegistry,
    aliases: HashMap<String, String>,
    deck_rules: HashMap<String, CardDeckRules>,
}

pub struct CardCatalog {
    cards_json: PathBuf,
    state: RwLock<CatalogState>,
    load_lock: Mutex<()>,
}

impl CardCatalog {
    pub fn new(cards_json: impl Into<PathBuf>) -> Self {
        Self {
            cards_json: cards_json.into(),
            state: RwLock::new(CatalogState {
                registry: CardRegistry::new(),
                aliases: HashMap::new(),
                deck_rules: HashMap::new(),
            }),
            load_lock: Mutex::new(()),
        }
    }

    pub fn cards_json_path(&self) -> &Path { &self.cards_json }

    pub fn ensure_cards<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> MtgResult<()> {
        let requested: BTreeSet<String> = names.into_iter().map(lookup_key).filter(|name| !name.is_empty()).collect();
        if requested.is_empty() {
            return Ok(());
        }

        if self.missing_names(&requested)?.is_empty() {
            return Ok(());
        }

        let _load_guard = self
            .load_lock
            .lock()
            .map_err(|_| MtgError::Catalog(CatalogError::LoadLockPoisoned))?;
        let missing = self.missing_names(&requested)?;
        if missing.is_empty() {
            return Ok(());
        }

        let file = File::open(&self.cards_json).map_err(|source| {
            MtgError::Catalog(CatalogError::Open {
                path: self.cards_json.clone(),
                source,
            })
        })?;
        // Pass 1 streams the catalog and keeps the records that name a missing card; pass 2 compiles them
        // in parallel. Compilation is independent per card (Ironsmith's artifact baker does the same).
        let mut records: Vec<Value> = Vec::new();
        let mut matched = BTreeSet::new();
        let mut visit = |card: &Value| {
            let card_names = card_lookup_names(card);
            if !card_names.iter().any(|name| missing.contains(name)) {
                return;
            }
            if card_names.iter().all(|name| matched.contains(name)) {
                return;
            }
            if !compilable_record(card, &missing) {
                return;
            }
            for name in card_names {
                matched.insert(name);
            }
            records.push(card.clone());
        };

        let mut deserializer = serde_json::Deserializer::from_reader(BufReader::new(file));
        Deserializer::deserialize_seq(&mut deserializer, CardArrayVisitor(&mut visit)).map_err(|source| {
            MtgError::Catalog(CatalogError::Parse {
                path: self.cards_json.clone(),
                source,
            })
        })?;
        deserializer.end().map_err(|source| {
            MtgError::Catalog(CatalogError::Parse {
                path: self.cards_json.clone(),
                source,
            })
        })?;

        let mut pending = Vec::with_capacity(records.len());
        for loaded in compile_records(&records, &missing)? {
            if let Some(loaded) = loaded? {
                pending.push(loaded);
            }
        }

        let unresolved: Vec<String> = missing.into_iter().filter(|name| !matched.contains(name)).collect();
        if !unresolved.is_empty() {
            return Err(MtgError::UnknownCards(unresolved));
        }

        let mut state = self
            .state
            .write()
            .map_err(|_| MtgError::Catalog(CatalogError::StateLockPoisoned))?;
        for loaded in pending {
            register_loaded(&mut state, loaded);
        }
        Ok(())
    }

    pub fn definition(&self, name: &str) -> Option<CardDefinition> { self.with_card(name, |definition, _| definition.clone()) }

    /// Borrow a loaded card definition and its deck-construction rules without cloning the
    /// whole compiled definition.
    pub fn with_card<R>(&self, name: &str, f: impl FnOnce(&CardDefinition, CardDeckRules) -> R) -> Option<R> {
        let state = self.state.read().ok()?;
        let canonical = state.aliases.get(&lookup_key(name))?;
        let definition = state.registry.get(canonical)?;
        let deck_rules = state.deck_rules.get(canonical).copied().unwrap_or(DEFAULT_DECK_RULES);
        Some(f(definition, deck_rules))
    }

    /// Maximum legal copies for `name`; unknown names default to singleton.
    pub fn copy_limit(&self, name: &str) -> CopyLimit {
        let Ok(state) = self.state.read() else {
            return CopyLimit::Singleton;
        };
        let Some(canonical) = state.aliases.get(&lookup_key(name)) else {
            return CopyLimit::Singleton;
        };
        state.deck_rules.get(canonical).map(|rules| rules.copy_limit).unwrap_or(CopyLimit::Singleton)
    }

    pub fn with_registry<R>(&self, f: impl FnOnce(&CardRegistry) -> MtgResult<R>) -> MtgResult<R> {
        let state = self.read_state()?;
        f(&state.registry)
    }

    fn read_state(&self) -> MtgResult<RwLockReadGuard<'_, CatalogState>> {
        self.state
            .read()
            .map_err(|_| MtgError::Catalog(CatalogError::StateLockPoisoned))
    }

    fn missing_names(&self, requested: &BTreeSet<String>) -> MtgResult<BTreeSet<String>> {
        let state = self.read_state()?;
        Ok(requested
            .iter()
            .filter(|name| !state.aliases.contains_key(*name))
            .cloned()
            .collect())
    }
}

struct LoadedCard {
    definitions: Vec<CardDefinition>,
    aliases: Vec<(String, String)>,
    deck_rules: CardDeckRules,
}

fn register_loaded(state: &mut CatalogState, loaded: LoadedCard) {
    for definition in loaded.definitions {
        let canonical = definition.card.name.to_string();
        state.registry.register(definition);
        state.aliases.insert(lookup_key(&canonical), canonical.clone());
        state.deck_rules.insert(canonical, loaded.deck_rules);
    }
    for (alias, canonical) in loaded.aliases {
        let key = lookup_key(&alias);
        if key.is_empty() || key == lookup_key(&canonical) {
            continue;
        }
        state.registry.register_alias(&alias, &canonical);
        state.aliases.insert(key, canonical);
    }
}

/// Stack for compile workers: the card compiler recurses deeply and guards it with `stacker` red zones of
/// several MiB, which re-map a fresh stack on every guarded call when the thread's own stack is small.
const COMPILE_STACK_SIZE: usize = 256 * 1024 * 1024;
const MAX_COMPILE_WORKERS: usize = 16;

/// The cheap checks `load_card_record` makes before compiling, so pass 1 keeps exactly the records it would.
fn compilable_record(card: &Value, requested: &BTreeSet<String>) -> bool {
    paper_printing(card).is_some_and(|card| RegistryCardInput::from_card(card.as_ref(), requested).is_some())
}

/// Compile `records` on worker threads; results keep input order, so the first error reported is the
/// first in catalog order, as with sequential loading.
fn compile_records(records: &[Value], requested: &BTreeSet<String>) -> MtgResult<Vec<MtgResult<Option<LoadedCard>>>> {
    if records.is_empty() {
        return Ok(Vec::new());
    }
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(records.len())
        .min(MAX_COMPILE_WORKERS);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut results: Vec<Option<MtgResult<Option<LoadedCard>>>> = (0..records.len()).map(|_| None).collect();
    let slots = std::sync::Mutex::new(&mut results);
    std::thread::scope(|scope| -> MtgResult<()> {
        for index in 0..workers {
            let (next, slots) = (&next, &slots);
            std::thread::Builder::new()
                .name(format!("agent-knights-compile-{index}"))
                .stack_size(COMPILE_STACK_SIZE)
                .spawn_scoped(scope, move || {
                    loop {
                        let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(card) = records.get(at) else { return };
                        let loaded = catch_unwind(AssertUnwindSafe(|| load_card_record(card, requested)))
                            .unwrap_or_else(|_| Err(MtgError::Catalog(CatalogError::CompileWorkerPanicked)));
                        let Ok(mut slots) = slots.lock() else { return };
                        slots[at] = Some(loaded);
                    }
                })
                .map_err(|error| MtgError::Catalog(CatalogError::CompileWorkerSpawn(error)))?;
        }
        Ok(())
    })?;
    Ok(results
        .into_iter()
        .map(|result| result.unwrap_or_else(|| Err(MtgError::Catalog(CatalogError::CompileWorkerExitedEarly))))
        .collect())
}

fn load_card_record(card: &Value, requested: &BTreeSet<String>) -> MtgResult<Option<LoadedCard>> {
    let Some(card) = paper_printing(card) else {
        return Ok(None);
    };
    let card = card.as_ref();
    // A card record rejected by the source (e.g. the art-series "Plains // Plains" shares the
    // lookup key "plains" with the real card) must be skipped, not abort the whole load.
    let Some(input) = RegistryCardInput::from_card(card, requested) else {
        return Ok(None);
    };

    let faces = card
        .get("card_faces")
        .and_then(Value::as_array)
        .filter(|faces| !faces.is_empty());
    let names = card_lookup_names(card);

    let deck_rules = CardDeckRules {
        copy_limit: copy_limit_for_card(card),
        can_be_commander: can_be_commander_for_card(card),
    };
    if let Some(faces) = faces {
        let layout = linked_face_layout(card);
        let transforming_dfc = is_transforming_dfc(card);
        let mut definitions = Vec::with_capacity(faces.len());
        for face in faces {
            let Some(face_name) = face.get("name").and_then(Value::as_str).map(str::trim) else {
                continue;
            };
            if face_name.is_empty() {
                continue;
            }
            let raw_oracle_text = face.get("oracle_text").and_then(value_to_string).unwrap_or_default();
            let metadata_lines = face_metadata_lines(card, face);
            let parse_input = build_parse_input(&metadata_lines, &raw_oracle_text);
            definitions.push(compile_definition(face_name, &parse_input, &raw_oracle_text)?);
        }
        if definitions.is_empty() {
            return Err(MtgError::CardCompilation {
                name: input.record.name.clone(),
                reason: CardCompilationReason::NoCompilableFaces,
            });
        }

        // Color identity belongs to the whole card (CR 903.4), not just the
        // face printed in the decklist slot.
        let combined_identity = definitions.iter().fold(ColorSet::COLORLESS, |identity, definition| {
            identity.union(definition.card.color_identity())
        });
        for index in 0..definitions.len() {
            let other_index = (0..definitions.len()).find(|other| *other != index);
            definitions[index].card.linked_face_layout = layout;
            definitions[index].card.transforming_dfc = transforming_dfc;
            definitions[index].card.rules_text_color_identity =
                definitions[index].card.rules_text_color_identity.union(combined_identity);
            if let Some(other_index) = other_index {
                let other_name = definitions[other_index].card.name.to_string();
                let other_id = definitions[other_index].card.id;
                definitions[index].card.other_face_name = Some(other_name);
                definitions[index].card.other_face = Some(other_id);
            }
        }

        let front_name = definitions[0].card.name.to_string();
        let face_names: Vec<String> = definitions.iter().map(|def| def.card.name.to_string()).collect();
        let mut aliases = Vec::new();
        for face_name in &face_names {
            aliases.push((face_name.clone(), face_name.clone()));
        }
        for name in names {
            if !face_names.iter().any(|face| face.eq_ignore_ascii_case(&name)) {
                aliases.push((name, front_name.clone()));
            }
        }
        aliases.push((input.record.name.clone(), front_name));
        Ok(Some(LoadedCard {
            definitions,
            aliases,
            deck_rules,
        }))
    } else {
        let definition = compile_definition(&input.record.name, &input.record.parse_input, &input.record.raw_oracle_text)?;
        let canonical = definition.card.name.to_string();
        let mut aliases = Vec::new();
        aliases.push((input.record.name.clone(), canonical.clone()));
        for name in names {
            aliases.push((name, canonical.clone()));
        }
        Ok(Some(LoadedCard {
            definitions: vec![definition],
            aliases,
            deck_rules,
        }))
    }
}

fn compile_definition(name: &str, parse_input: &str, raw_oracle_text: &str) -> MtgResult<CardDefinition> {
    let compiled = catch_unwind(AssertUnwindSafe(|| {
        ironsmith_registry::compile_to_runtime_definition(name, parse_input.to_owned(), false)
    }));
    match compiled {
        Ok(Ok(definition)) => return Ok(definition),
        Ok(Err(error)) if raw_oracle_text.trim().is_empty() => {
            return Err(MtgError::CardCompilation {
                name: name.to_owned(),
                reason: CardCompilationReason::Compile(error),
            });
        }
        Ok(Err(_)) | Err(_) => {}
    }

    let fallback = catch_unwind(AssertUnwindSafe(|| {
        ironsmith_registry::compile_to_runtime_definition(name, raw_oracle_text.to_owned(), false)
    }));
    match fallback {
        Ok(Ok(definition)) => Ok(definition),
        Ok(Err(error)) => Err(MtgError::CardCompilation {
            name: name.to_owned(),
            reason: CardCompilationReason::Compile(error),
        }),
        Err(_) => Err(MtgError::CardCompilation {
            name: name.to_owned(),
            reason: CardCompilationReason::CompilerPanicked,
        }),
    }
}

fn paper_printing(card: &Value) -> Option<Cow<'_, Value>> {
    if card.get("digital").and_then(Value::as_bool) != Some(true) {
        return Some(Cow::Borrowed(card));
    }
    if card.pointer("/legalities/commander").and_then(Value::as_str) != Some("legal") {
        return None;
    }
    let mut card = card.clone();
    card["digital"] = Value::Bool(false);
    Some(Cow::Owned(card))
}

fn card_lookup_names(card: &Value) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(name) = card.get("name").and_then(Value::as_str) {
        let key = lookup_key(name);
        if !key.is_empty() {
            names.push(key);
        }
    }
    if let Some(faces) = card.get("card_faces").and_then(Value::as_array) {
        for face in faces {
            if let Some(name) = face.get("name").and_then(Value::as_str) {
                let key = lookup_key(name);
                if !key.is_empty() && !names.contains(&key) {
                    names.push(key);
                }
            }
        }
    }
    names
}

fn linked_face_layout(card: &Value) -> LinkedFaceLayout {
    match card.get("layout").and_then(Value::as_str).map(str::trim) {
        // Modal DFCs share the linked-face machinery, but transforming_dfc
        // distinguishes them from true transforming DFCs (CR 712.8a/12).
        Some("transform") | Some("modal_dfc") => LinkedFaceLayout::TransformLike,
        Some("split") => LinkedFaceLayout::Split,
        Some("flip") => LinkedFaceLayout::Flip,
        Some("prepare") => LinkedFaceLayout::Prepare,
        _ => LinkedFaceLayout::None,
    }
}

fn is_transforming_dfc(card: &Value) -> bool { card.get("layout").and_then(Value::as_str).map(str::trim) == Some("transform") }

fn card_oracle_text(card: &Value) -> String {
    let mut texts = Vec::new();
    if let Some(text) = card.get("oracle_text").and_then(Value::as_str) {
        texts.push(text);
    }
    if let Some(faces) = card.get("card_faces").and_then(Value::as_array) {
        for face in faces {
            if let Some(text) = face.get("oracle_text").and_then(Value::as_str) {
                texts.push(text);
            }
        }
    }
    texts.join("\n")
}

fn can_be_commander_for_card(card: &Value) -> bool { card_oracle_text(card).to_lowercase().contains("can be your commander") }

fn copy_limit_for_card(card: &Value) -> CopyLimit {
    let text = card_oracle_text(card).to_lowercase();
    let card_names = card_lookup_names(card);
    let mut search = 0usize;
    while let Some(offset) = text[search..].find("cards named ") {
        let index = search + offset;
        let prefix_start = text[..index].rfind(['.', '\n', ';']).map(|at| at + 1).unwrap_or(0);
        let prefix = &text[prefix_start..index];
        let allowed_by_deck =
            prefix.contains("deck can have") || prefix.contains("deck may have") || prefix.contains("you may have");
        if allowed_by_deck {
            let tail = &text[index + "cards named ".len()..];
            let name_list = tail.split('.').next().unwrap_or(tail);
            if card_names.iter().any(|name| name_list.contains(name.as_str())) {
                if prefix.contains("any number of") {
                    return CopyLimit::Unlimited;
                }
                if let Some(position) = prefix.rfind("up to ") {
                    if let Some(limit) = parse_count_word(&prefix[position + "up to ".len()..]) {
                        return CopyLimit::UpTo(limit);
                    }
                }
            }
        }
        search = index + "cards named ".len();
    }
    CopyLimit::Singleton
}

fn parse_count_word(raw: &str) -> Option<u32> {
    let mut total = 0u32;
    let mut saw_number = false;
    'tokens: for raw_token in raw.split_whitespace() {
        let token = raw_token.trim_matches(|ch: char| !ch.is_alphanumeric() && ch != '-');
        if token.is_empty() {
            continue;
        }
        for part in token.split('-').filter(|part| !part.is_empty()) {
            let Some(value) = parse_count_component(part) else {
                break 'tokens;
            };
            saw_number = true;
            if value == 100 {
                total = total.max(1).saturating_mul(100);
            } else {
                total = total.saturating_add(value);
            }
        }
    }
    saw_number.then_some(total)
}

fn parse_count_component(part: &str) -> Option<u32> {
    if let Ok(value) = part.parse::<u32>() {
        return Some(value);
    }
    let value = match part.to_ascii_lowercase().as_str() {
        "zero" => 0,
        "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        "thirteen" => 13,
        "fourteen" => 14,
        "fifteen" => 15,
        "sixteen" => 16,
        "seventeen" => 17,
        "eighteen" => 18,
        "nineteen" => 19,
        "twenty" => 20,
        "thirty" => 30,
        "forty" => 40,
        "fifty" => 50,
        "sixty" => 60,
        "seventy" => 70,
        "eighty" => 80,
        "ninety" => 90,
        "hundred" => 100,
        _ => return None,
    };
    Some(value)
}

fn lookup_key(name: &str) -> String { normalize_lookup_name(name.trim()).to_lowercase() }

struct CardArrayVisitor<'a, F: FnMut(&Value)>(&'a mut F);

impl<'de, F: FnMut(&Value)> Visitor<'de> for CardArrayVisitor<'_, F> {
    type Value = ();

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("an array of card records")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self::Value, A::Error> {
        while let Some(card) = sequence.next_element::<Value>()? {
            (self.0)(&card);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_path() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cards_small.json") }

    #[test]
    fn loads_and_caches_cards_from_fixture() {
        let catalog = CardCatalog::new(fixture_path());
        catalog.ensure_cards(["Plains", "isamaru, hound of konda"]).unwrap();
        assert!(catalog.definition("PLAINS").is_some());
        assert!(catalog.definition("Isamaru, Hound of Konda").is_some());
        catalog.ensure_cards(["Plains"]).unwrap();
    }

    #[test]
    fn skips_unadmitted_records_that_collide_with_a_requested_name() {
        let path = std::env::temp_dir().join(format!("agent-knights-catalog-collision-{}.json", std::process::id()));
        let cards = r#"[
            {
                "name": "Plains // Plains",
                "layout": "art_series",
                "card_faces": [
                    { "name": "Plains", "type_line": "Card // Card" },
                    { "name": "Plains", "type_line": "Card // Card" }
                ],
                "legalities": { "commander": "not_legal" }
            },
            {
                "name": "Plains",
                "layout": "normal",
                "mana_cost": "",
                "type_line": "Basic Land — Plains",
                "oracle_text": "({T}: Add {W}.)",
                "legalities": { "commander": "legal" }
            }
        ]"#;
        std::fs::write(&path, cards).unwrap();
        let catalog = CardCatalog::new(&path);
        let result = catalog.ensure_cards(["Plains"]);
        let _ = std::fs::remove_file(&path);
        result.unwrap();
        assert!(catalog.definition("Plains").is_some());
    }

    #[test]
    fn reports_unknown_cards() {
        let catalog = CardCatalog::new(fixture_path());
        let error = catalog.ensure_cards(["Not A Real Card"]).unwrap_err();
        match error {
            MtgError::UnknownCards(names) => assert_eq!(names, vec!["not a real card".to_owned()]),
            other => panic!("expected UnknownCards, got {other:?}"),
        }
    }
}
