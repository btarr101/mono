use std::collections::BTreeMap;

use agent_knights_core::{GameSetup, PriorityPromptPolicy, SeatId};
use ironsmith::{
    cards::CardDefinition,
    color::ColorSet,
    types::{CardType, Supertype},
};

use crate::{
    catalog::CardCatalog,
    error::{MtgError, MtgResult},
    import::DeckImporter,
};

pub const DEFAULT_MAX_TURNS: u32 = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeckEntry {
    pub count: u32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedDeck {
    pub commander: Vec<DeckEntry>,
    pub mainboard: Vec<DeckEntry>,
    pub sideboard: Vec<DeckEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedDeck {
    pub name: String,
    pub source: Option<String>,
    pub commander: Vec<DeckEntry>,
    pub mainboard: Vec<DeckEntry>,
}

impl ResolvedDeck {
    pub fn commander_count(&self) -> usize { self.commander.iter().map(|entry| entry.count as usize).sum() }

    pub fn mainboard_count(&self) -> usize { self.mainboard.iter().map(|entry| entry.count as usize).sum() }

    pub fn commander_names(&self) -> impl Iterator<Item = &str> { self.commander.iter().map(|entry| entry.name.as_str()) }

    pub fn mainboard_names(&self) -> impl Iterator<Item = &str> { self.mainboard.iter().map(|entry| entry.name.as_str()) }

    /// Canonical decklist text that re-imports deterministically without network access.
    pub fn to_decklist(&self) -> String {
        let mut text = String::from("Commander\n");
        for entry in &self.commander {
            text.push_str(&format!("{} {}\n", entry.count, entry.name));
        }
        text.push_str("\nDeck\n");
        for entry in &self.mainboard {
            text.push_str(&format!("{} {}\n", entry.count, entry.name));
        }
        text
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedSeat {
    pub seat: SeatId,
    pub player_name: String,
    pub deck: ResolvedDeck,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineSetup {
    pub seats: Vec<PreparedSeat>,
    pub seed: u64,
    pub max_turns: u32,
    pub priority_prompt_policy: PriorityPromptPolicy,
    /// See `GameSetup::lazy_priority_seats`.
    pub lazy_priority_seats: Vec<SeatId>,
}

pub fn parse_deck_text(text: &str) -> MtgResult<ParsedDeck> {
    let mut section = DeckSection::Main;
    let mut commander = BTreeMap::new();
    let mut mainboard = BTreeMap::new();
    let mut sideboard = BTreeMap::new();

    for (line_index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("//") || line.starts_with('#') {
            continue;
        }
        if let Some(next) = parse_section_header(line) {
            section = next;
            continue;
        }
        let (count, name) =
            parse_card_line(line).map_err(|error| MtgError::DeckParse(format!("line {}: {error}", line_index + 1)))?;
        let target = match section {
            DeckSection::Commander => &mut commander,
            DeckSection::Main => &mut mainboard,
            DeckSection::Sideboard => &mut sideboard,
        };
        *target.entry(name).or_insert(0) += count;
    }

    Ok(ParsedDeck {
        commander: into_entries(commander),
        mainboard: into_entries(mainboard),
        sideboard: into_entries(sideboard),
    })
}

pub fn validate_deck_text(catalog: &CardCatalog, text: &str, name: String, source: Option<String>) -> MtgResult<ResolvedDeck> {
    validate_parsed_deck(catalog, parse_deck_text(text)?, name, source)
}

pub fn validate_parsed_deck(
    catalog: &CardCatalog,
    parsed: ParsedDeck,
    name: String,
    source: Option<String>,
) -> MtgResult<ResolvedDeck> {
    let mut errors = Vec::new();
    let commander_count = count_cards(&parsed.commander);
    let main_count = count_cards(&parsed.mainboard);

    if !matches!(commander_count, 1 | 2) {
        errors.push(format!("Commander deck needs 1 or 2 commanders, found {commander_count}"));
    }
    let expected_main = match commander_count {
        1 => 99,
        2 => 98,
        _ => 0,
    };
    if expected_main > 0 && main_count != expected_main {
        errors.push(format!(
            "Commander main deck must contain {expected_main} cards, found {main_count}"
        ));
    }
    if !parsed.sideboard.is_empty() {
        errors.push("Commander sideboards are not supported".to_owned());
    }

    let requested_names = parsed
        .commander
        .iter()
        .chain(&parsed.mainboard)
        .map(|entry| entry.name.as_str());
    match catalog.ensure_cards(requested_names) {
        Ok(()) => {}
        Err(MtgError::UnknownCards(names)) => {
            errors.push(format!("unknown or unsupported cards: {}", names.join(", ")));
            return Err(MtgError::InvalidDeck(errors));
        }
        Err(error) => return Err(error),
    }

    let mut commander_entries = Vec::with_capacity(parsed.commander.len());
    let mut mainboard_entries = Vec::with_capacity(parsed.mainboard.len());
    let mut commander_definitions = Vec::new();
    let mut mainboard_definitions = Vec::new();

    for entry in parsed.commander {
        let Some(definition) = catalog.definition(&entry.name) else {
            errors.push(format!("unknown or unsupported card: {}", entry.name));
            continue;
        };
        let canonical = definition.card.name.to_string();
        commander_entries.push(DeckEntry {
            count: entry.count,
            name: canonical,
        });
        commander_definitions.push((entry.count, definition));
    }
    for entry in parsed.mainboard {
        let Some(definition) = catalog.definition(&entry.name) else {
            errors.push(format!("unknown or unsupported card: {}", entry.name));
            continue;
        };
        let canonical = definition.card.name.to_string();
        mainboard_entries.push(DeckEntry {
            count: entry.count,
            name: canonical,
        });
        mainboard_definitions.push((entry.count, definition));
    }

    let mut commander_identity = ColorSet::COLORLESS;
    for (_, definition) in &commander_definitions {
        if !is_legendary_creature(definition) {
            errors.push(format!(
                "{} is not a supported Commander (legendary creature required)",
                definition.card.name
            ));
        }
        commander_identity = commander_identity.union(definition.card.color_identity());
    }

    let mut counts: BTreeMap<String, (u32, bool)> = BTreeMap::new();
    for (count, definition) in &commander_definitions {
        counts
            .entry(definition.card.name.to_string())
            .or_insert((0, is_basic_land(definition)))
            .0 += *count;
    }
    for (count, definition) in &mainboard_definitions {
        if !commander_identity.contains_all(definition.card.color_identity()) {
            errors.push(format!("{} is outside the commander's color identity", definition.card.name));
        }
        counts
            .entry(definition.card.name.to_string())
            .or_insert((0, is_basic_land(definition)))
            .0 += *count;
    }
    for (card_name, (count, basic)) in counts {
        if count > 1 && !basic {
            errors.push(format!("{card_name} appears {count} times (singleton rule)"));
        }
    }

    if errors.is_empty() {
        Ok(ResolvedDeck {
            name,
            source,
            commander: commander_entries,
            mainboard: mainboard_entries,
        })
    } else {
        Err(MtgError::InvalidDeck(errors))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupProgress {
    ResolvingDecks { completed: usize, total: usize },
    LoadingCards,
    ValidatingDecks { completed: usize, total: usize },
}

pub async fn prepare_engine_setup(catalog: &CardCatalog, importer: &DeckImporter, setup: &GameSetup) -> MtgResult<EngineSetup> {
    prepare_engine_setup_with_progress(catalog, importer, setup, |_| {}).await
}

pub async fn prepare_engine_setup_with_progress(
    catalog: &CardCatalog,
    importer: &DeckImporter,
    setup: &GameSetup,
    mut on_progress: impl FnMut(SetupProgress),
) -> MtgResult<EngineSetup> {
    if !(2..=4).contains(&setup.decks.len()) {
        return Err(MtgError::InvalidSetup(format!(
            "expected 2 to 4 decks, got {}",
            setup.decks.len()
        )));
    }
    if let Some(names) = &setup.deck_names {
        if names.len() != setup.decks.len() {
            return Err(MtgError::InvalidSetup("deck_names length must match decks".to_owned()));
        }
    }
    if let Some(names) = &setup.player_names {
        if names.len() != setup.decks.len() {
            return Err(MtgError::InvalidSetup("player_names length must match decks".to_owned()));
        }
    }

    let total = setup.decks.len();
    on_progress(SetupProgress::ResolvingDecks { completed: 0, total });
    let mut resolved_inputs = Vec::with_capacity(total);
    for (index, input) in setup.decks.iter().enumerate() {
        let fallback_name = format!("Deck {}", index + 1);
        resolved_inputs.push(importer.resolve(input, &fallback_name).await?);
        on_progress(SetupProgress::ResolvingDecks {
            completed: index + 1,
            total,
        });
    }

    // Load every deck's cards in one catalog pass. Each `ensure_cards` call can
    // stream the full cards.json, so validating decks one-by-one scans it once
    // per seat (minutes on the real catalog during resume).
    let mut parsed_decks = Vec::with_capacity(resolved_inputs.len());
    for resolved_input in &resolved_inputs {
        parsed_decks.push(parse_deck_text(&resolved_input.text)?);
    }
    on_progress(SetupProgress::LoadingCards);
    let requested_names = parsed_decks
        .iter()
        .flat_map(|parsed| parsed.commander.iter().chain(&parsed.mainboard))
        .map(|entry| entry.name.as_str());
    catalog.ensure_cards(requested_names)?;

    on_progress(SetupProgress::ValidatingDecks { completed: 0, total });
    let mut seats = Vec::with_capacity(total);
    for (index, (resolved_input, parsed)) in resolved_inputs.into_iter().zip(parsed_decks).enumerate() {
        let deck_name = setup
            .deck_names
            .as_ref()
            .map(|names| names[index].clone())
            .unwrap_or(resolved_input.suggested_name);
        let player_name = setup
            .player_names
            .as_ref()
            .map(|names| names[index].clone())
            .unwrap_or_else(|| format!("Seat {}", index + 1));
        let deck = validate_parsed_deck(catalog, parsed, deck_name, resolved_input.source)?;
        seats.push(PreparedSeat {
            seat: SeatId::from_index(index),
            player_name,
            deck,
        });
        on_progress(SetupProgress::ValidatingDecks {
            completed: index + 1,
            total,
        });
    }

    let lazy_priority_seats = resolve_lazy_priority_seats(setup, seats.len())?;

    Ok(EngineSetup {
        seats,
        seed: setup.base_seed.unwrap_or(0),
        max_turns: setup.max_turns.unwrap_or(DEFAULT_MAX_TURNS).max(1),
        priority_prompt_policy: setup.resolved_priority_prompt_policy(),
        lazy_priority_seats,
    })
}

fn resolve_lazy_priority_seats(setup: &GameSetup, seat_count: usize) -> MtgResult<Vec<SeatId>> {
    let Some(indices) = setup.lazy_priority_seats.as_ref().filter(|indices| !indices.is_empty()) else {
        return Ok(Vec::new());
    };
    let setup_revision_ok = setup.resolved_simulator_revision().uses_auto_passes();
    let segments_ok = !setup
        .simulator_revision_segments
        .iter()
        .flatten()
        .any(|segment| !segment.simulator_revision.uses_auto_passes());
    if !setup_revision_ok || !segments_ok {
        return Err(MtgError::InvalidSetup(
            "lazy priority seats require a simulator revision with auto passes".to_owned(),
        ));
    }
    let mut lazy_priority_seats = Vec::with_capacity(indices.len());
    for &index in indices {
        if index >= seat_count {
            return Err(MtgError::InvalidSetup(format!(
                "lazy priority seat {index} is out of range for {seat_count} seats"
            )));
        }
        lazy_priority_seats.push(SeatId::from_index(index));
    }
    Ok(lazy_priority_seats)
}

fn is_basic_land(definition: &CardDefinition) -> bool {
    definition.card.supertypes.contains(&Supertype::Basic) && definition.card.card_types.contains(&CardType::Land)
}

fn is_legendary_creature(definition: &CardDefinition) -> bool {
    definition.card.supertypes.contains(&Supertype::Legendary) && definition.card.card_types.contains(&CardType::Creature)
}

fn count_cards(entries: &[DeckEntry]) -> usize { entries.iter().map(|entry| entry.count as usize).sum() }

fn into_entries(counts: BTreeMap<String, u32>) -> Vec<DeckEntry> {
    counts.into_iter().map(|(name, count)| DeckEntry { count, name }).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeckSection {
    Commander,
    Main,
    Sideboard,
}

fn parse_section_header(line: &str) -> Option<DeckSection> {
    let normalized = line.trim_end_matches(':').trim().to_ascii_lowercase();
    match normalized.as_str() {
        "commander" | "commanders" => Some(DeckSection::Commander),
        "deck" | "mainboard" | "main" => Some(DeckSection::Main),
        "sideboard" | "companion" | "maybeboard" | "stickers" => Some(DeckSection::Sideboard),
        _ => None,
    }
}

fn parse_card_line(line: &str) -> Result<(u32, String), String> {
    let line = line.strip_prefix("SB:").map(str::trim).unwrap_or(line);
    let mut parts = line.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or_default();
    let rest = parts.next().map(str::trim).filter(|rest| !rest.is_empty());

    let count_text = first.strip_suffix('x').or_else(|| first.strip_suffix('X')).unwrap_or(first);
    if !count_text.is_empty() && count_text.chars().all(|ch| ch.is_ascii_digit()) {
        if let Some(rest) = rest {
            let count = count_text
                .parse::<u32>()
                .map_err(|error| format!("invalid card count: {error}"))?;
            if count == 0 {
                return Err("card count must be positive".to_owned());
            }
            return Ok((count, normalize_card_name(rest)));
        }
    }

    let name = normalize_card_name(line);
    if name.is_empty() {
        return Err("empty card name".to_owned());
    }
    Ok((1, name))
}

fn normalize_card_name(raw: &str) -> String {
    let mut name = raw.replace("$foil", " ").replace("*F*", " ").replace('★', " ");
    name = name.trim().to_owned();
    if let Some(index) = name.rfind(" (") {
        if name[index + 2..].contains(')') {
            name.truncate(index);
        }
    }
    if let Some(index) = name.rfind(" [") {
        if name[index + 2..].contains(']') {
            name.truncate(index);
        }
    }
    let normalized = name.trim().replace(" / ", " // ");
    ironsmith_card_source::normalize_lookup_name(&normalized).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use agent_knights_core::{SimulatorRevision, SimulatorRevisionSegment};

    use super::*;

    fn lazy_setup(revision: Option<SimulatorRevision>, seats: Option<Vec<usize>>) -> GameSetup {
        GameSetup {
            decks: Vec::new(),
            deck_names: None,
            player_names: None,
            base_seed: None,
            max_turns: None,
            message_timeout: None,
            action_timeout: None,
            greetings: None,
            silent_seats: None,
            table_talk: None,
            priority_prompt_policy: None,
            simulator_revision: revision,
            simulator_revision_segments: None,
            lazy_priority_seats: seats,
        }
    }

    #[test]
    fn lazy_priority_seats_need_auto_passes_and_valid_seats() {
        let current = lazy_setup(Some(SimulatorRevision::QaFixesV1), Some(vec![1, 3]));
        assert_eq!(
            resolve_lazy_priority_seats(&current, 4).unwrap(),
            vec![SeatId::from_index(1), SeatId::from_index(3)]
        );
        assert!(matches!(
            resolve_lazy_priority_seats(&lazy_setup(Some(SimulatorRevision::QaFixesV1), Some(vec![4])), 4),
            Err(MtgError::InvalidSetup(_))
        ));
        for revision in [SimulatorRevision::LegacyV1, SimulatorRevision::SkipPolicyV1] {
            assert!(matches!(
                resolve_lazy_priority_seats(&lazy_setup(Some(revision), Some(vec![0])), 4),
                Err(MtgError::InvalidSetup(_))
            ));
        }

        let mut segmented = lazy_setup(Some(SimulatorRevision::QaFixesV1), Some(vec![0]));
        segmented.simulator_revision_segments = Some(vec![SimulatorRevisionSegment {
            from_action_index: 0,
            simulator_revision: SimulatorRevision::LegacyV1,
            priority_prompt_policy: None,
        }]);
        assert!(matches!(
            resolve_lazy_priority_seats(&segmented, 4),
            Err(MtgError::InvalidSetup(_))
        ));
        assert!(resolve_lazy_priority_seats(&lazy_setup(None, None), 4).unwrap().is_empty());
    }

    #[test]
    fn parses_sections_and_quantities() {
        let deck = parse_deck_text("Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n2 Forest (M21) 1\n").unwrap();
        assert_eq!(
            deck.commander,
            vec![DeckEntry {
                count: 1,
                name: "Isamaru, Hound of Konda".to_owned()
            }]
        );
        assert_eq!(
            deck.mainboard,
            vec![
                DeckEntry {
                    count: 2,
                    name: "Forest".to_owned()
                },
                DeckEntry {
                    count: 99,
                    name: "Plains".to_owned()
                },
            ]
        );
        assert!(deck.sideboard.is_empty());
    }

    #[test]
    fn bare_card_names_default_to_one_and_x_suffix_is_accepted() {
        let deck = parse_deck_text("Deck\nSol Ring\n2x Forest\n").unwrap();
        assert_eq!(
            deck.mainboard,
            vec![
                DeckEntry {
                    count: 2,
                    name: "Forest".to_owned()
                },
                DeckEntry {
                    count: 1,
                    name: "Sol Ring".to_owned()
                },
            ]
        );
    }

    #[test]
    fn zero_count_is_rejected() {
        let error = parse_deck_text("Deck\n0 Forest\n").unwrap_err();
        assert!(matches!(error, MtgError::DeckParse(_)));
    }
}
