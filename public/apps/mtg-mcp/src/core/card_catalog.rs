use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap},
    fs::File,
    io::BufReader,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    time::Instant,
};

use anyhow::{Context, Result, anyhow, bail};
use ironsmith::{
    card::LinkedFaceLayout,
    cards::{CardDefinition, CardRegistry},
};
use ironsmith_card_source::{RegistryCardInput, build_parse_input, face_metadata_lines, normalize_lookup_name, value_to_string};
use serde::{
    Deserializer,
    de::{SeqAccess, Visitor},
};
use serde_json::Value;

use super::diagnostics::Diagnostics;

pub struct CardCatalog {
    cards_json: PathBuf,
    registry: CardRegistry,
    aliases: HashMap<String, String>,
    diagnostics: Diagnostics,
}

impl CardCatalog {
    pub fn new(cards_json: PathBuf) -> Self {
        Self {
            cards_json,
            registry: CardRegistry::new(),
            aliases: HashMap::new(),
            diagnostics: Diagnostics::default(),
        }
    }

    pub fn with_diagnostics(mut self, diagnostics: Diagnostics) -> Self {
        self.diagnostics = diagnostics;
        self
    }

    pub fn cards_json_path(&self) -> &Path { &self.cards_json }

    pub fn get(&self, name: &str) -> Option<&CardDefinition> {
        let key = lookup_key(name);
        let canonical = self.aliases.get(&key)?;
        self.registry.get(canonical)
    }

    pub fn registry(&self) -> &CardRegistry { &self.registry }

    pub fn ensure_cards<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) -> Result<()> {
        let requested: BTreeSet<String> = names.into_iter().map(lookup_key).filter(|name| !name.is_empty()).collect();
        if requested.is_empty() {
            return Ok(());
        }

        let missing: BTreeSet<String> = requested
            .iter()
            .filter(|name| !self.aliases.contains_key(*name))
            .cloned()
            .collect();
        if missing.is_empty() {
            return Ok(());
        }

        let file = File::open(&self.cards_json).with_context(|| {
            format!(
                "open card catalog {} (run `cargo run -p mtg-mcp -- sync-cards` or set MTG_MCP_CARDS_JSON)",
                self.cards_json.display()
            )
        })?;
        let started = Instant::now();
        self.diagnostics.log(format!(
            "catalog: loading {} cards ({} missing)",
            requested.len(),
            missing.len()
        ));
        let reader = BufReader::new(file);
        let mut visit = |card: &Value| {
            let name = card.get("name").and_then(Value::as_str).unwrap_or("?");
            let card_started = Instant::now();
            match self.load_card_value(card, &missing) {
                Ok(true) => self.diagnostics.log(format!(
                    "catalog: compiled {name} in {}ms",
                    card_started.elapsed().as_millis()
                )),
                Ok(false) => {}
                Err(error) => {
                    self.diagnostics.log(format!("catalog: failed {name}: {error}"));
                    eprintln!("failed to load {name} from {}: {error}", self.cards_json.display());
                }
            }
        };
        let mut deserializer = serde_json::Deserializer::from_reader(reader);
        Deserializer::deserialize_seq(&mut deserializer, CardArrayVisitor(&mut visit))
            .map_err(|error| anyhow!("parse card catalog {}: {error}", self.cards_json.display()))?;
        deserializer
            .end()
            .map_err(|error| anyhow!("parse card catalog {}: {error}", self.cards_json.display()))?;

        let unresolved: Vec<_> = requested
            .iter()
            .filter(|name| !self.aliases.contains_key(*name))
            .cloned()
            .collect();
        if !unresolved.is_empty() {
            self.diagnostics
                .log(format!("catalog: unresolved cards: {}", unresolved.join(", ")));
            bail!("unknown or unsupported cards: {}", unresolved.join(", "));
        }
        self.diagnostics.log(format!(
            "catalog: loaded {} requested cards in {}ms",
            requested.len(),
            started.elapsed().as_millis()
        ));
        Ok(())
    }

    fn load_card_value(&mut self, card: &Value, requested: &BTreeSet<String>) -> Result<bool> {
        let names = card_names(card);
        let matched: Vec<String> = names
            .iter()
            .map(|name| lookup_key(name))
            .filter(|name| requested.contains(name))
            .collect();
        if matched.is_empty() || matched.iter().all(|name| self.aliases.contains_key(name)) {
            return Ok(false);
        }

        let display_name = card.get("name").and_then(Value::as_str).unwrap_or("unknown card");
        self.diagnostics.log(format!("catalog: compiling {display_name}"));

        let Some(card) = Self::paper_printing(card) else {
            return Ok(false);
        };
        let card = card.as_ref();

        let no_includes = BTreeSet::new();
        if RegistryCardInput::from_card(card, &no_includes).is_none() {
            return Ok(false);
        }

        let faces = card
            .get("card_faces")
            .and_then(Value::as_array)
            .filter(|faces| !faces.is_empty());

        if let Some(faces) = faces {
            self.load_multi_face_card(card, faces, &names)?;
        } else {
            self.load_single_face_card(card, &no_includes, &names)?;
        }
        Ok(true)
    }

    fn paper_printing(card: &Value) -> Option<Cow<'_, Value>> {
        // Scryfall's oracle bulk sometimes picks a digital-only printing (e.g. MTGO
        // Masters) for cards that exist in paper, marking the representative
        // `digital: true`. Admit commander-legal cards regardless; Alchemy-only
        // cards are `commander: not_legal` and stay excluded.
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

    fn load_single_face_card(&mut self, card: &Value, included: &BTreeSet<String>, names: &[String]) -> Result<()> {
        let input =
            RegistryCardInput::from_card(card, included).ok_or_else(|| anyhow!("card is not admitted by the card source"))?;
        let definition = compile_definition(&input.record.name, &input.record.parse_input, &input.record.raw_oracle_text)?;
        let canonical = definition.card.name.clone();
        self.register_definition(definition);
        self.insert_alias(&input.record.name, &canonical);
        for name in names {
            self.insert_alias(name, &canonical);
        }
        Ok(())
    }

    fn load_multi_face_card(&mut self, card: &Value, faces: &[Value], names: &[String]) -> Result<()> {
        let layout = linked_face_layout(card);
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
            bail!("card has no compilable faces");
        }

        for index in 0..definitions.len() {
            let other_index = (0..definitions.len()).find(|other| *other != index);
            definitions[index].card.linked_face_layout = layout;
            definitions[index].card.transforming_dfc = layout == LinkedFaceLayout::TransformLike;
            if let Some(other_index) = other_index {
                let other_name = definitions[other_index].card.name.clone();
                let other_id = definitions[other_index].card.id;
                definitions[index].card.other_face_name = Some(other_name);
                definitions[index].card.other_face = Some(other_id);
            }
        }

        let front_name = definitions[0].card.name.clone();
        let mut face_names = Vec::new();
        for definition in definitions {
            face_names.push(definition.card.name.clone());
            self.register_definition(definition);
        }
        for face_name in &face_names {
            self.insert_alias(face_name, face_name);
        }
        if let Some(root_name) = names.first() {
            if !face_names.iter().any(|face| face.eq_ignore_ascii_case(root_name)) {
                self.insert_alias(root_name, &front_name);
            }
        }
        Ok(())
    }

    fn register_definition(&mut self, definition: CardDefinition) {
        let canonical = definition.card.name.clone();
        self.registry.register(definition);
        self.insert_alias(&canonical, &canonical);
    }

    fn insert_alias(&mut self, alias: &str, canonical: &str) {
        let key = lookup_key(alias);
        if key.is_empty() {
            return;
        }
        self.aliases.insert(key, canonical.to_string());
        if alias != canonical && !alias.eq_ignore_ascii_case(canonical) {
            self.registry.register_alias(alias, canonical);
        }
    }
}

fn lookup_key(name: &str) -> String { normalize_lookup_name(name.trim()).to_lowercase() }

fn card_names(card: &Value) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(name) = card.get("name").and_then(Value::as_str) {
        names.push(normalize_lookup_name(name));
    }
    if let Some(faces) = card.get("card_faces").and_then(Value::as_array) {
        for face in faces {
            if let Some(name) = face.get("name").and_then(Value::as_str) {
                let normalized = normalize_lookup_name(name);
                if !normalized.is_empty() && !names.contains(&normalized) {
                    names.push(normalized);
                }
            }
        }
    }
    names
}

fn linked_face_layout(card: &Value) -> LinkedFaceLayout {
    match card.get("layout").and_then(Value::as_str).map(str::trim) {
        Some("transform") => LinkedFaceLayout::TransformLike,
        Some("split") => LinkedFaceLayout::Split,
        Some("flip") => LinkedFaceLayout::Flip,
        _ => LinkedFaceLayout::None,
    }
}

fn compile_definition(name: &str, parse_input: &str, raw_oracle_text: &str) -> Result<CardDefinition> {
    let compiled = catch_unwind(AssertUnwindSafe(|| {
        ironsmith_registry::compile_to_runtime_definition(name, parse_input.to_string(), false)
    }));
    match compiled {
        Ok(Ok(definition)) => return Ok(definition),
        Ok(Err(error)) if raw_oracle_text.trim().is_empty() => {
            return Err(anyhow!("compile {name}: {error}"));
        }
        Ok(Err(_)) | Err(_) => {}
    }

    let fallback = catch_unwind(AssertUnwindSafe(|| {
        ironsmith_registry::compile_to_runtime_definition(name, raw_oracle_text.to_string(), false)
    }));
    match fallback {
        Ok(Ok(definition)) => Ok(definition),
        Ok(Err(error)) => Err(anyhow!("compile {name}: {error}")),
        Err(_) => Err(anyhow!("compile {name}: compiler panicked")),
    }
}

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
