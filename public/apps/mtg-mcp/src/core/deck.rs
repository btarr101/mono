use std::collections::BTreeMap;

use ironsmith::{
    cards::CardDefinition,
    types::{CardType, Supertype},
};
use serde::{Deserialize, Serialize};

use super::card_catalog::CardCatalog;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckEntry {
    pub count: u32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckSnapshot {
    pub name: String,
    pub commander: Vec<DeckEntry>,
    pub mainboard: Vec<DeckEntry>,
    pub source: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedDeck {
    pub commander: Vec<DeckEntry>,
    pub mainboard: Vec<DeckEntry>,
    pub sideboard: Vec<DeckEntry>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DeckValidation {
    pub valid: bool,
    pub commander: Vec<DeckEntry>,
    pub mainboard: Vec<DeckEntry>,
    pub errors: Vec<String>,
}

impl DeckSnapshot {
    pub fn commander_names(&self) -> impl Iterator<Item = &str> { self.commander.iter().map(|entry| entry.name.as_str()) }

    pub fn expanded_mainboard(&self) -> Vec<String> { expand_entries(&self.mainboard) }

    pub fn expanded_commanders(&self) -> Vec<String> { expand_entries(&self.commander) }
}

pub fn parse_deck(input: &str) -> Result<ParsedDeck, String> {
    let mut section = Section::Main;
    let mut commander = BTreeMap::new();
    let mut mainboard = BTreeMap::new();
    let mut sideboard = BTreeMap::new();
    let mut errors = Vec::new();

    for (line_number, raw_line) in input.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("//") || line.starts_with('#') {
            continue;
        }

        if let Some(next) = parse_header(line) {
            section = next;
            continue;
        }

        match parse_card_line(line) {
            Ok((count, name)) => {
                let target = match section {
                    Section::Commander => &mut commander,
                    Section::Main => &mut mainboard,
                    Section::Sideboard => &mut sideboard,
                };
                *target.entry(name).or_insert(0) += count;
            }
            Err(error) => errors.push(format!("line {}: {error}", line_number + 1)),
        }
    }

    if !errors.is_empty() {
        return Err(errors.join("; "));
    }

    Ok(ParsedDeck {
        commander: counts_to_entries(commander),
        mainboard: counts_to_entries(mainboard),
        sideboard: counts_to_entries(sideboard),
    })
}

pub fn validate_deck_text(catalog: &mut CardCatalog, input: &str) -> DeckValidation {
    let parsed = match parse_deck(input) {
        Ok(parsed) => parsed,
        Err(error) => {
            return DeckValidation {
                valid: false,
                commander: Vec::new(),
                mainboard: Vec::new(),
                errors: vec![error],
            };
        }
    };
    validate_parsed_deck(catalog, parsed)
}

pub fn validate_parsed_deck(catalog: &mut CardCatalog, parsed: ParsedDeck) -> DeckValidation {
    let mut errors = Vec::new();
    let commander_count = parsed.commander.iter().map(|entry| entry.count).sum::<u32>() as usize;
    let mainboard_count = parsed.mainboard.iter().map(|entry| entry.count).sum::<u32>() as usize;
    let sideboard_count = parsed.sideboard.iter().map(|entry| entry.count).sum::<u32>() as usize;

    if commander_count != 1 && commander_count != 2 {
        errors.push(format!("Commander deck needs 1 or 2 commanders, found {commander_count}"));
    }
    let expected_main = match commander_count {
        1 => 99,
        2 => 98,
        _ => 0,
    };
    if expected_main != 0 && mainboard_count != expected_main {
        errors.push(format!(
            "Commander main deck must contain {expected_main} cards, found {mainboard_count}"
        ));
    }
    if sideboard_count > 0 {
        errors.push("Commander sideboards are not supported yet".to_string());
    }

    let all_names = parsed
        .commander
        .iter()
        .chain(&parsed.mainboard)
        .map(|entry| entry.name.as_str());
    if let Err(error) = catalog.ensure_cards(all_names) {
        errors.push(error.to_string());
        return DeckValidation {
            valid: false,
            commander: parsed.commander,
            mainboard: parsed.mainboard,
            errors,
        };
    }

    let commanders: Vec<(u32, &CardDefinition)> = parsed
        .commander
        .iter()
        .filter_map(|entry| catalog.get(&entry.name).map(|definition| (entry.count, definition)))
        .collect();
    let mut commander_identity = ironsmith::color::ColorSet::COLORLESS;
    for (_, definition) in &commanders {
        if !is_legendary_creature(definition) {
            errors.push(format!(
                "{} is not a supported Commander (legendary creature required)",
                definition.card.name
            ));
        }
        commander_identity = commander_identity.union(definition.card.color_identity());
    }

    let mut counts: BTreeMap<String, (u32, bool)> = BTreeMap::new();
    for (count, definition) in &commanders {
        let key = definition.card.name.clone();
        counts.entry(key).or_insert((0, false)).0 += *count;
    }
    for entry in &parsed.mainboard {
        let Some(definition) = catalog.get(&entry.name) else {
            continue;
        };
        let identity = definition.card.color_identity();
        if !commander_identity.contains_all(identity) {
            errors.push(format!("{} is outside the commander's color identity", definition.card.name));
        }
        counts
            .entry(definition.card.name.clone())
            .or_insert((0, is_basic_land(definition)))
            .0 += entry.count;
    }

    for (name, (count, basic_land)) in counts {
        if count > 1 && !basic_land {
            errors.push(format!("{name} appears {count} times (singleton rule)"));
        }
    }

    DeckValidation {
        valid: errors.is_empty(),
        commander: parsed.commander,
        mainboard: parsed.mainboard,
        errors,
    }
}

pub fn is_basic_land(definition: &CardDefinition) -> bool {
    definition.card.supertypes.contains(&Supertype::Basic) && definition.card.card_types.contains(&CardType::Land)
}

pub fn is_legendary_creature(definition: &CardDefinition) -> bool {
    definition.card.supertypes.contains(&Supertype::Legendary) && definition.card.card_types.contains(&CardType::Creature)
}

pub fn expand_entries(entries: &[DeckEntry]) -> Vec<String> {
    let mut names = Vec::new();
    for entry in entries {
        for _ in 0..entry.count {
            names.push(entry.name.clone());
        }
    }
    names
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Commander,
    Main,
    Sideboard,
}

fn parse_header(line: &str) -> Option<Section> {
    let normalized = line.trim_end_matches(':').trim().to_ascii_lowercase();
    match normalized.as_str() {
        "commander" | "commanders" => Some(Section::Commander),
        "deck" | "mainboard" | "main" => Some(Section::Main),
        "sideboard" => Some(Section::Sideboard),
        "companion" | "maybeboard" | "stickers" => Some(Section::Sideboard),
        _ => None,
    }
}

fn parse_card_line(line: &str) -> Result<(u32, String), String> {
    let line = line.strip_prefix("SB:").map(str::trim).unwrap_or(line);
    let mut parts = line.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or_default();
    let rest = parts.next().map(str::trim).filter(|rest| !rest.is_empty());

    let count = first.strip_suffix('x').or_else(|| first.strip_suffix('X')).unwrap_or(first);
    if count.chars().all(|ch| ch.is_ascii_digit()) && !count.is_empty() && rest.is_some() {
        let count = count.parse::<u32>().map_err(|error| format!("invalid card count: {error}"))?;
        if count == 0 {
            return Err("card count must be positive".to_string());
        }
        return Ok((count, normalize_card_name(rest.unwrap_or_default())));
    }

    let name = normalize_card_name(line);
    if name.is_empty() {
        return Err("empty card name".to_string());
    }
    Ok((1, name))
}

fn normalize_card_name(raw: &str) -> String {
    let mut name = raw.replace("$foil", " ").replace("*F*", " ").replace('★', " ");
    name = name.trim().to_string();

    if let Some(index) = name.rfind(" (") {
        let suffix = &name[index + 2..];
        if suffix.contains(')') {
            name.truncate(index);
        }
    }
    if let Some(index) = name.rfind(" [") {
        let suffix = &name[index + 2..];
        if suffix.contains(']') {
            name.truncate(index);
        }
    }

    let normalized = name.trim().replace(" / ", " // ");
    let normalized = ironsmith_card_source::normalize_lookup_name(&normalized);
    normalized.trim().to_string()
}

fn counts_to_entries(counts: BTreeMap<String, u32>) -> Vec<DeckEntry> {
    counts.into_iter().map(|(name, count)| DeckEntry { count, name }).collect()
}
