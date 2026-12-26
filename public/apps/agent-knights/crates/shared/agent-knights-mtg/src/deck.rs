use std::{collections::BTreeMap, sync::Arc};

use agent_knights_core::{GameSetup, PriorityPromptPolicy, SeatId};
use ironsmith::{
    cards::CardDefinition,
    color::ColorSet,
    types::{CardType, Subtype, Supertype},
};

use crate::{
    catalog::{CardCatalog, CardDeckRules, CopyLimit},
    error::{DeckLineParseError, DeckParseError, DeckValidationError, EngineError, InvalidSetupReason, MtgError, MtgResult},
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
        let commander: Vec<String> = self
            .commander
            .iter()
            .map(|entry| format!("{} {}", entry.count, entry.name))
            .collect();
        let mainboard: Vec<String> = self
            .mainboard
            .iter()
            .map(|entry| format!("{} {}", entry.count, entry.name))
            .collect();
        format_decklist_sections(commander.iter().map(String::as_str), mainboard.iter().map(String::as_str))
    }
}

/// Shared canonical formatter for imported and resolved decklists.
pub fn format_decklist_sections<'a>(
    commander: impl IntoIterator<Item = &'a str>,
    mainboard: impl IntoIterator<Item = &'a str>,
) -> String {
    let mut text = String::from("Commander\n");
    for line in commander {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("\nDeck\n");
    for line in mainboard {
        text.push_str(line);
        text.push('\n');
    }
    text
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
        let (count, name) = parse_card_line(line).map_err(|reason| {
            MtgError::DeckParse(DeckParseError::Line {
                line: line_index + 1,
                reason,
            })
        })?;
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

    if commander_count != 1 && commander_count != 2 {
        errors.push(DeckValidationError::CommanderCount { found: commander_count });
    }
    let expected_main = match commander_count {
        1 => 99,
        2 => 98,
        _ => 0,
    };
    if expected_main > 0 && main_count != expected_main {
        errors.push(DeckValidationError::MainboardCount {
            expected: expected_main,
            found: main_count,
        });
    }
    if !parsed.sideboard.is_empty() {
        errors.push(DeckValidationError::SideboardsUnsupported);
    }

    let requested_names = parsed
        .commander
        .iter()
        .chain(&parsed.mainboard)
        .map(|entry| entry.name.as_str());
    match catalog.ensure_cards(requested_names) {
        Ok(()) => {}
        Err(MtgError::UnknownCards(names)) => {
            errors.push(DeckValidationError::UnknownCards(names));
            return Err(MtgError::InvalidDeck(errors));
        }
        Err(error) => return Err(error),
    }

    let mut commander_entries = Vec::with_capacity(parsed.commander.len());
    let mut mainboard_entries = Vec::with_capacity(parsed.mainboard.len());
    let mut commander_definitions = Vec::new();
    let mut mainboard_definitions = Vec::new();

    for entry in parsed.commander {
        let Some(definition) = catalog.with_card(&entry.name, |definition, rules| ValidatedCard {
            canonical: definition.card.name.to_string(),
            color_identity: definition.card.color_identity(),
            commander_legal: is_commander_legal(definition, rules),
            basic_land: is_basic_land(definition),
            copy_limit: rules.copy_limit,
        }) else {
            errors.push(DeckValidationError::UnknownCard(entry.name));
            continue;
        };
        commander_entries.push(DeckEntry {
            count: entry.count,
            name: definition.canonical.clone(),
        });
        commander_definitions.push((entry.count, definition));
    }
    for entry in parsed.mainboard {
        let Some(definition) = catalog.with_card(&entry.name, |definition, rules| ValidatedCard {
            canonical: definition.card.name.to_string(),
            color_identity: definition.card.color_identity(),
            commander_legal: is_commander_legal(definition, rules),
            basic_land: is_basic_land(definition),
            copy_limit: rules.copy_limit,
        }) else {
            errors.push(DeckValidationError::UnknownCard(entry.name));
            continue;
        };
        mainboard_entries.push(DeckEntry {
            count: entry.count,
            name: definition.canonical.clone(),
        });
        mainboard_definitions.push((entry.count, definition));
    }

    let mut commander_identity = ColorSet::COLORLESS;
    for (_, definition) in &commander_definitions {
        if !definition.commander_legal {
            errors.push(DeckValidationError::UnsupportedCommander {
                card: definition.canonical.clone(),
            });
        }
        commander_identity = commander_identity.union(definition.color_identity);
    }

    let mut counts: BTreeMap<String, CopyCount> = BTreeMap::new();
    for (count, definition) in &commander_definitions {
        let limit = if definition.basic_land {
            CopyLimit::Unlimited
        } else {
            definition.copy_limit
        };
        counts
            .entry(definition.canonical.clone())
            .and_modify(|entry| entry.count += *count)
            .or_insert(CopyCount { count: *count, limit });
    }
    for (count, definition) in &mainboard_definitions {
        if !commander_identity.contains_all(definition.color_identity) {
            errors.push(DeckValidationError::OutsideColorIdentity {
                card: definition.canonical.clone(),
            });
        }
        let limit = if definition.basic_land {
            CopyLimit::Unlimited
        } else {
            definition.copy_limit
        };
        counts
            .entry(definition.canonical.clone())
            .and_modify(|entry| entry.count += *count)
            .or_insert(CopyCount { count: *count, limit });
    }
    for (card, CopyCount { count, limit }) in counts {
        match limit {
            CopyLimit::Unlimited => {}
            CopyLimit::UpTo(maximum) if count > maximum => {
                errors.push(DeckValidationError::CopyLimitExceeded { card, count, maximum });
            }
            CopyLimit::UpTo(_) => {}
            CopyLimit::Singleton if count > 1 => {
                errors.push(DeckValidationError::SingletonExceeded { card, count });
            }
            CopyLimit::Singleton => {}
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

struct ValidatedCard {
    canonical: String,
    color_identity: ColorSet,
    commander_legal: bool,
    basic_land: bool,
    copy_limit: CopyLimit,
}

struct CopyCount {
    count: u32,
    limit: CopyLimit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupProgress {
    ResolvingDecks { completed: usize, total: usize },
    LoadingCards,
    ValidatingDecks { completed: usize, total: usize },
}

pub async fn prepare_engine_setup(
    catalog: Arc<CardCatalog>,
    importer: &DeckImporter,
    setup: &GameSetup,
) -> MtgResult<EngineSetup> {
    prepare_engine_setup_with_progress(catalog, importer, setup, |_| {}).await
}

pub async fn prepare_engine_setup_with_progress(
    catalog: Arc<CardCatalog>,
    importer: &DeckImporter,
    setup: &GameSetup,
    on_progress: impl Fn(SetupProgress) + Send + Sync + 'static,
) -> MtgResult<EngineSetup> {
    setup.validate()?;

    let total = setup.seats.len();
    on_progress(SetupProgress::ResolvingDecks { completed: 0, total });
    let mut resolved_inputs = Vec::with_capacity(total);
    for (index, seat) in setup.seats.iter().enumerate() {
        let fallback_name = format!("Deck {}", index + 1);
        resolved_inputs.push(importer.resolve(&seat.deck, &fallback_name).await?);
        on_progress(SetupProgress::ResolvingDecks {
            completed: index + 1,
            total,
        });
    }

    // Parsing, catalog streaming, and validation are CPU/disk heavy; keep
    // them off the async runtime so HTTP/SSE/MCP tasks stay responsive.
    let setup_for_setup = setup.clone();
    let engine_setup = tokio::task::spawn_blocking(move || -> MtgResult<EngineSetup> {
        // Load every deck's cards in one catalog pass. Each `ensure_cards` call
        // can stream the full cards.json, so validating decks one-by-one scans
        // it once per seat (minutes on the real catalog during resume).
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
        for (index, ((resolved_input, parsed), seat_setup)) in resolved_inputs
            .into_iter()
            .zip(parsed_decks)
            .zip(&setup_for_setup.seats)
            .enumerate()
        {
            let deck_name = seat_setup.deck_name.clone().unwrap_or(resolved_input.suggested_name);
            let player_name = seat_setup
                .player_name
                .clone()
                .unwrap_or_else(|| format!("Seat {}", index + 1));
            let deck = validate_parsed_deck(&catalog, parsed, deck_name, resolved_input.source)?;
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

        let lazy_priority_seats = resolve_lazy_priority_seats(&setup_for_setup, seats.len())?;

        Ok(EngineSetup {
            seats,
            seed: setup_for_setup.base_seed.unwrap_or(0),
            max_turns: setup_for_setup.max_turns.unwrap_or(DEFAULT_MAX_TURNS).max(1),
            priority_prompt_policy: setup_for_setup.resolved_priority_prompt_policy(),
            lazy_priority_seats,
        })
    })
    .await
    .map_err(|error| MtgError::Engine(EngineError::SetupTask(error)))?;
    engine_setup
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
        return Err(MtgError::InvalidSetup(InvalidSetupReason::LazySeatsRequireAutoPasses));
    }
    let mut lazy_priority_seats = Vec::with_capacity(indices.len());
    for &index in indices {
        if index >= seat_count {
            return Err(MtgError::InvalidSetup(InvalidSetupReason::LazyPrioritySeatOutOfRange {
                index,
                seat_count,
            }));
        }
        lazy_priority_seats.push(SeatId::from_index(index));
    }
    Ok(lazy_priority_seats)
}

fn is_basic_land(definition: &CardDefinition) -> bool {
    definition.card.supertypes.contains(&Supertype::Basic) && definition.card.card_types.contains(&CardType::Land)
}

fn is_commander_legal(definition: &CardDefinition, rules: CardDeckRules) -> bool {
    if rules.can_be_commander {
        return true;
    }
    let card = &definition.card;
    if !card.supertypes.contains(&Supertype::Legendary) {
        return false;
    }
    card.card_types.contains(&CardType::Creature)
        || card.subtypes.contains(&Subtype::Vehicle)
        || (card.subtypes.contains(&Subtype::Spacecraft) && card.power_toughness.is_some())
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

fn parse_card_line(line: &str) -> Result<(u32, String), DeckLineParseError> {
    let line = line.strip_prefix("SB:").map(str::trim).unwrap_or(line);
    let mut parts = line.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or_default();
    let rest = parts.next().map(str::trim).filter(|rest| !rest.is_empty());

    let count_text = first.strip_suffix('x').or_else(|| first.strip_suffix('X')).unwrap_or(first);
    if !count_text.is_empty() && count_text.chars().all(|ch| ch.is_ascii_digit()) {
        if let Some(rest) = rest {
            let count = count_text.parse::<u32>()?;
            if count == 0 {
                return Err(DeckLineParseError::ZeroCardCount);
            }
            return Ok((count, normalize_card_name(rest)));
        }
    }

    let name = normalize_card_name(line);
    if name.is_empty() {
        return Err(DeckLineParseError::EmptyCardName);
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
            seats: Vec::new(),
            base_seed: None,
            max_turns: None,
            message_timeout: None,
            action_timeout: None,
            table_talk: None,
            tts_enabled: None,
            tts_speed: None,
            tts_instructions: None,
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
        match error {
            MtgError::DeckParse(DeckParseError::Line {
                line: 2,
                reason: DeckLineParseError::ZeroCardCount,
            }) => {}
            other => panic!("expected a zero-count deck parse error, got {other:?}"),
        }
    }

    #[test]
    fn overflowing_card_count_is_rejected_with_line_context() {
        let error = parse_deck_text("Deck\n4294967296 Forest\n").unwrap_err();
        match error {
            MtgError::DeckParse(DeckParseError::Line {
                line: 2,
                reason: DeckLineParseError::InvalidCardCount(_),
            }) => {}
            other => panic!("expected an invalid card count error, got {other:?}"),
        }
    }

    fn copy_limit_fixture() -> (std::path::PathBuf, CardCatalog) {
        let path = std::env::temp_dir().join(format!(
            "agent-knights-deck-rules-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let legal = serde_json::json!({ "commander": "legal" });
        let cards = serde_json::json!([
            {
                "name": "Black Commander", "layout": "normal", "mana_cost": "{2}{B}{B}",
                "type_line": "Legendary Creature — Human", "oracle_text": "", "power": "3", "toughness": "3",
                "legalities": legal
            },
            {
                "name": "Blue Commander", "layout": "normal", "mana_cost": "{2}{U}{U}",
                "type_line": "Legendary Creature — Human", "oracle_text": "", "power": "3", "toughness": "3",
                "legalities": legal
            },
            {
                "name": "Swamp", "layout": "normal", "mana_cost": "",
                "type_line": "Basic Land — Swamp", "oracle_text": "({T}: Add {B}.)",
                "legalities": legal
            },
            {
                "name": "Wastes", "layout": "normal", "mana_cost": "",
                "type_line": "Basic Land — Wastes", "oracle_text": "({T}: Add {C}.)",
                "legalities": legal
            },
            {
                "name": "Sol Ring", "layout": "normal", "mana_cost": "{1}",
                "type_line": "Artifact", "oracle_text": "{T}: Add {C}{C}.",
                "legalities": legal
            },
            {
                "name": "Planeswalker Commander", "layout": "normal", "mana_cost": "{2}{W}",
                "type_line": "Legendary Planeswalker — Test", "loyalty": "4",
                "oracle_text": "+1: Draw a card.\nPlaneswalker Commander can be your commander.",
                "legalities": legal
            },
            {
                "name": "Ordinary Planeswalker", "layout": "normal", "mana_cost": "{2}{W}",
                "type_line": "Legendary Planeswalker — Test", "loyalty": "4",
                "oracle_text": "+1: Draw a card.",
                "legalities": legal
            },
            {
                "name": "Vehicle Commander", "layout": "normal", "mana_cost": "{1}{U}{R}",
                "type_line": "Legendary Artifact — Vehicle", "power": "4", "toughness": "4",
                "oracle_text": "Crew 3",
                "legalities": legal
            },
            {
                "name": "Spacecraft Commander", "layout": "normal", "mana_cost": "{2}",
                "type_line": "Legendary Artifact — Spacecraft", "power": "3", "toughness": "3",
                "oracle_text": "",
                "legalities": legal
            },
            {
                "name": "Legendary Relic", "layout": "normal", "mana_cost": "{2}",
                "type_line": "Legendary Artifact — Equipment", "oracle_text": "",
                "legalities": legal
            },
            {
                "name": "Nazgûl", "layout": "normal", "mana_cost": "{2}{B}",
                "type_line": "Creature — Wraith Knight", "power": "2", "toughness": "3",
                "oracle_text": "A deck can have up to nine cards named Nazgûl.",
                "legalities": legal
            },
            {
                "name": "Relentless Rats", "layout": "normal", "mana_cost": "{2}{B}",
                "type_line": "Creature — Rat", "power": "2", "toughness": "2",
                "oracle_text": "A deck can have any number of cards named Relentless Rats.",
                "legalities": legal
            },
            {
                "name": "Fell the Profane // Fell Mire", "layout": "modal_dfc",
                "card_faces": [
                    {
                        "name": "Fell the Profane", "mana_cost": "{2}{B}{B}", "type_line": "Instant",
                        "oracle_text": "Destroy target creature or planeswalker."
                    },
                    {
                        "name": "Fell Mire", "mana_cost": "", "type_line": "Land",
                        "oracle_text": "{T}: Add {B}."
                    }
                ],
                "legalities": legal
            },
            {
                "name": "Clearwater Pathway // Murkwater Pathway", "layout": "modal_dfc",
                "card_faces": [
                    {
                        "name": "Clearwater Pathway", "mana_cost": "", "type_line": "Land",
                        "oracle_text": "{T}: Add {U}."
                    },
                    {
                        "name": "Murkwater Pathway", "mana_cost": "", "type_line": "Land",
                        "oracle_text": "{T}: Add {B}."
                    }
                ],
                "legalities": legal
            }
        ]);
        std::fs::write(&path, serde_json::to_string(&cards).unwrap()).unwrap();
        let catalog = CardCatalog::new(&path);
        (path, catalog)
    }

    fn commander_deck(commander: &str, mainboard: &[(&str, u32)]) -> ParsedDeck {
        let mut mainboard_entries: BTreeMap<String, u32> = BTreeMap::new();
        let mut total = 0;
        for (name, count) in mainboard {
            *mainboard_entries.entry((*name).to_owned()).or_insert(0) += *count;
            total += *count;
        }
        if total < 99 {
            *mainboard_entries.entry("Wastes".to_owned()).or_insert(0) += 99 - total;
        }
        ParsedDeck {
            commander: vec![DeckEntry {
                count: 1,
                name: commander.to_owned(),
            }],
            mainboard: into_entries(mainboard_entries),
            sideboard: Vec::new(),
        }
    }

    fn run_with_large_stack(test: impl FnOnce() + Send + 'static) {
        // Card compilation for cards with deck-construction rules text is
        // recursive and needs more than the default test-thread stack in debug.
        std::thread::Builder::new()
            .name("deck-rules-test".to_owned())
            .stack_size(32 * 1024 * 1024)
            .spawn(test)
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn commander_copy_limits_follow_card_rules_text() {
        run_with_large_stack(|| {
            let (path, catalog) = copy_limit_fixture();
            catalog
                .ensure_cards(["Black Commander", "Nazgûl", "Relentless Rats", "Sol Ring"])
                .unwrap();
            assert_eq!(catalog.copy_limit("Nazgûl"), CopyLimit::UpTo(9));
            assert_eq!(catalog.copy_limit("Relentless Rats"), CopyLimit::Unlimited);
            assert_eq!(catalog.copy_limit("Sol Ring"), CopyLimit::Singleton);

            let nine_nazgul = validate_parsed_deck(
                &catalog,
                commander_deck("Black Commander", &[("Nazgûl", 9)]),
                "nazgul".to_owned(),
                None,
            );
            assert!(nine_nazgul.is_ok(), "9x Nazgul should be legal: {nine_nazgul:?}");

            let ten_nazgul = validate_parsed_deck(
                &catalog,
                commander_deck("Black Commander", &[("Nazgûl", 10)]),
                "nazgul-over".to_owned(),
                None,
            );
            match &ten_nazgul {
                Err(MtgError::InvalidDeck(_)) => {}
                other => panic!("expected invalid deck, got {other:?}"),
            }

            let rats = validate_parsed_deck(
                &catalog,
                commander_deck("Black Commander", &[("Relentless Rats", 20)]),
                "rats".to_owned(),
                None,
            );
            assert!(rats.is_ok(), "any-number cards should pass: {rats:?}");

            let two_rings = validate_parsed_deck(
                &catalog,
                commander_deck("Black Commander", &[("Sol Ring", 2)]),
                "rings".to_owned(),
                None,
            );
            match &two_rings {
                Err(MtgError::InvalidDeck(_)) => {}
                other => panic!("expected invalid deck, got {other:?}"),
            }
            std::fs::remove_file(path).ok();
        });
    }

    #[test]
    fn planeswalker_commanders_need_the_can_be_your_commander_line() {
        run_with_large_stack(|| {
            let (path, catalog) = copy_limit_fixture();
            catalog
                .ensure_cards(["Planeswalker Commander", "Ordinary Planeswalker"])
                .unwrap();

            let legal = validate_parsed_deck(
                &catalog,
                commander_deck("Planeswalker Commander", &[]),
                "planeswalker".to_owned(),
                None,
            );
            assert!(legal.is_ok(), "planeswalker commander should validate: {legal:?}");

            let unsupported = validate_parsed_deck(
                &catalog,
                commander_deck("Ordinary Planeswalker", &[]),
                "unsupported".to_owned(),
                None,
            );
            match &unsupported {
                Err(MtgError::InvalidDeck(errors)) => assert!(
                    errors.iter().any(|error| {
                        if let DeckValidationError::UnsupportedCommander { card } = error {
                            card == "Ordinary Planeswalker"
                        } else {
                            false
                        }
                    }),
                    "expected UnsupportedCommander, got {errors:?}"
                ),
                other => panic!("expected invalid deck, got {other:?}"),
            }
            std::fs::remove_file(path).ok();
        });
    }

    #[test]
    fn vehicles_and_spacecraft_can_be_commanders_but_other_artifacts_cannot() {
        run_with_large_stack(|| {
            let (path, catalog) = copy_limit_fixture();
            catalog
                .ensure_cards(["Vehicle Commander", "Spacecraft Commander", "Legendary Relic"])
                .unwrap();

            for commander in ["Vehicle Commander", "Spacecraft Commander"] {
                let deck = validate_parsed_deck(
                    &catalog,
                    commander_deck(commander, &[]),
                    format!("commander-{commander}"),
                    None,
                );
                assert!(deck.is_ok(), "{commander} should validate: {deck:?}");
            }

            let relic = validate_parsed_deck(
                &catalog,
                commander_deck("Legendary Relic", &[]),
                "relic".to_owned(),
                None,
            );
            match &relic {
                Err(MtgError::InvalidDeck(errors)) => assert!(
                    errors.iter().any(|error| {
                        if let DeckValidationError::UnsupportedCommander { card } = error {
                            card == "Legendary Relic"
                        } else {
                            false
                        }
                    }),
                    "expected UnsupportedCommander, got {errors:?}"
                ),
                other => panic!("expected invalid deck, got {other:?}"),
            }
            std::fs::remove_file(path).ok();
        });
    }

    #[test]
    fn modal_dfc_decks_validate_in_full_and_front_face_forms() {
        run_with_large_stack(|| {
            let (path, catalog) = copy_limit_fixture();
            catalog
                .ensure_cards(["Fell the Profane // Fell Mire", "Clearwater Pathway // Murkwater Pathway"])
                .unwrap();
            let full = catalog.definition("Fell the Profane // Fell Mire").unwrap();
            assert_eq!(full.card.name.to_string(), "Fell the Profane");
            assert_eq!(full.card.linked_face_layout, ironsmith::card::LinkedFaceLayout::TransformLike);
            assert!(!full.card.transforming_dfc);
            assert_eq!(catalog.definition("Fell Mire").unwrap().card.name.to_string(), "Fell Mire");

            for name in ["Fell the Profane // Fell Mire", "Fell the Profane"] {
                let deck = validate_parsed_deck(
                    &catalog,
                    commander_deck("Black Commander", &[(name, 1)]),
                    format!("mdfc-{name}"),
                    None,
                );
                assert!(deck.is_ok(), "{name} should validate: {deck:?}");
            }

            let pathway = validate_parsed_deck(
                &catalog,
                commander_deck("Blue Commander", &[("Clearwater Pathway // Murkwater Pathway", 1)]),
                "pathway".to_owned(),
                None,
            );
            match pathway {
                Err(MtgError::InvalidDeck(errors)) => assert!(
                    errors
                        .iter()
                        .any(|error| error.to_string().contains("outside the commander's color identity")),
                    "{errors:?}"
                ),
                other => panic!("blue-only commander must reject the black back face: {other:?}"),
            }
            std::fs::remove_file(path).ok();
        });
    }
}
