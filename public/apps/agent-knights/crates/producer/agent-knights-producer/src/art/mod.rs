use std::collections::HashMap;

use agent_knights_artifacts::{
    ArtBible, CanonLedger, CardArtReference, CharacterBible, MangaPanel, MangaScript, PanelPrompt, PanelPrompts, PanelReference,
    SCHEMA_VERSION, SeatInfo, Storyboard, StoryboardFrame,
};
use sha2::{Digest, Sha256};

const ART_STYLE: &str = "black-and-white manga screentone, bold ink lines, dynamic shonen staging, high-contrast tones";
const BATTLE_STAGING: &str = "Visual metaphor: stage the Commander card game as an epic in-world magical battle — the players are battle-mages commanding real summoned creatures, spells, artifacts, and enchantments that manifest as dramatic supernatural effects around a war table/arena; keep recognizable card-game cues (glowing arcane cards and commander sigils) while making it read as shonen magical combat";
const NEGATIVE_PROMPT: &str = "text, speech bubbles, lettering, captions, watermark, signature, frame borders, photorealistic";
const INK_PALETTE: [&str; 3] = ["ink black", "paper white", "screentone grey"];
const BIBLE_ACCENT: &str = "accent crimson";
const CHARACTER_ACCENTS: [&str; 4] = ["crimson accent", "cobalt accent", "emerald accent", "amber accent"];

pub fn build_art_bible(canon: &CanonLedger) -> ArtBible { build_art_bible_with_card_references(canon, Vec::new()) }

pub fn build_art_bible_with_card_references(canon: &CanonLedger, card_references: Vec<CardArtReference>) -> ArtBible {
    let characters = canon.seats.iter().map(build_character_bible).collect();
    let palette = INK_PALETTE
        .iter()
        .copied()
        .chain(std::iter::once(BIBLE_ACCENT))
        .map(str::to_owned)
        .collect();

    ArtBible {
        schema: format!("ak.art_bible.v{SCHEMA_VERSION}"),
        game_id: canon.game_id.clone(),
        style: ART_STYLE.to_owned(),
        palette,
        characters,
        card_references,
    }
}

pub fn build_panel_prompts(
    canon: &CanonLedger,
    script: &MangaScript,
    storyboard: &Storyboard,
    art_bible: &ArtBible,
) -> PanelPrompts {
    let mut frames: HashMap<&str, &StoryboardFrame> = HashMap::new();
    for page in &storyboard.pages {
        for frame in &page.frames {
            frames.entry(frame.panel_id.as_str()).or_insert(frame);
        }
    }

    let panels = script
        .scenes
        .iter()
        .flat_map(|scene| scene.panels.iter())
        .map(|panel| {
            build_panel_prompt(
                canon,
                &script.game_id,
                panel,
                frames.get(panel.panel_id.as_str()).copied(),
                art_bible,
            )
        })
        .collect();

    PanelPrompts {
        schema: format!("ak.panel_prompts.v{SCHEMA_VERSION}"),
        game_id: script.game_id.clone(),
        style: art_bible.style.clone(),
        panels,
    }
}

fn build_character_bible(seat: &SeatInfo) -> CharacterBible {
    CharacterBible {
        seat: seat.seat,
        player_name: seat.player_name.clone(),
        design: character_design(seat),
        palette: character_palette(seat.seat),
        motifs: character_motifs(seat),
    }
}

fn character_design(seat: &SeatInfo) -> String {
    let mut design = format!(
        "{}: pilot of the {} deck; commander {} as signature visual anchor",
        seat.player_name.trim(),
        seat.deck_name.trim(),
        seat.commander.trim()
    );
    if let Some(personality) = seat
        .personality
        .as_deref()
        .map(str::trim)
        .filter(|personality| !personality.is_empty())
    {
        design.push_str("; personality: ");
        design.push_str(personality);
    }
    design.push_str("; bold ink silhouette and expressive face");
    design
}

fn character_palette(seat: usize) -> Vec<String> {
    let accent = CHARACTER_ACCENTS[seat % CHARACTER_ACCENTS.len()];
    INK_PALETTE
        .iter()
        .copied()
        .chain(std::iter::once(accent))
        .map(str::to_owned)
        .collect()
}

fn character_motifs(seat: &SeatInfo) -> Vec<String> {
    let mut motifs = Vec::new();
    let commander = seat.commander.trim();
    if !commander.is_empty() {
        motifs.push(commander.to_owned());
    }
    let deck = seat.deck_name.trim();
    if !deck.is_empty() && !motifs.iter().any(|motif| motif == deck) {
        motifs.push(deck.to_owned());
    }
    let player = seat.player_name.trim();
    if !player.is_empty() {
        motifs.push(format!("{player} signature silhouette"));
    }
    motifs
}

fn build_panel_prompt(
    canon: &CanonLedger,
    game_id: &str,
    panel: &MangaPanel,
    frame: Option<&StoryboardFrame>,
    art_bible: &ArtBible,
) -> PanelPrompt {
    let positive = build_positive_prompt(canon, panel, art_bible);
    let negative = NEGATIVE_PROMPT.to_owned();
    let aspect_ratio = aspect_ratio_for(frame);
    let seed = prompt_seed(game_id, &panel.panel_id, &positive, &negative, &aspect_ratio);
    let prompt_hash = prompt_hash(&positive, &negative, &aspect_ratio, seed);
    let references = build_references(canon, panel, art_bible);

    PanelPrompt {
        panel_id: panel.panel_id.clone(),
        positive,
        negative,
        seed,
        aspect_ratio,
        references,
        prompt_hash,
    }
}

fn build_positive_prompt(canon: &CanonLedger, panel: &MangaPanel, art_bible: &ArtBible) -> String {
    let mut parts = vec![art_bible.style.trim().to_owned(), BATTLE_STAGING.to_owned()];

    let setting = panel.setting.trim();
    if !setting.is_empty() {
        parts.push(format!("Setting: {setting}"));
    }

    for character in &panel.characters {
        let subject = match art_bible.characters.iter().find(|bible| bible.seat == character.seat) {
            Some(bible) => format!("{} ({})", bible.player_name, bible.design),
            None => {
                let name = canon
                    .seats
                    .iter()
                    .find(|seat| seat.seat == character.seat)
                    .map(|seat| seat.player_name.as_str())
                    .unwrap_or("unknown player");
                format!("{name} (seat {})", character.seat)
            }
        };
        parts.push(format!(
            "{subject}; expression: {}; action: {}",
            character.expression.trim(),
            character.action.trim()
        ));
    }

    if !panel.cards_depicted.is_empty() {
        let cards = panel
            .cards_depicted
            .iter()
            .map(|depiction| {
                let role = depiction.role.trim();
                match card_reference_for(art_bible, &depiction.card) {
                    Some(reference) => {
                        let kind = if reference.in_universe {
                            "in-universe Magic card"
                        } else {
                            "Magic card"
                        };
                        let artist = reference.artist.as_deref().unwrap_or("unknown artist");
                        let collector = reference.collector_number.as_deref().unwrap_or("?");
                        format!(
                            "{} ({role}) — visual reference: actual {kind} illustration for {} from {} #{collector} by {artist}",
                            depiction.card.trim(),
                            depiction.card.trim(),
                            reference.set_name,
                        )
                    }
                    None => format!("{} ({role})", depiction.card.trim()),
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        parts.push(format!("Cards depicted: {cards}"));
    }

    if let Some(notes) = panel.visual_notes.as_deref().map(str::trim).filter(|notes| !notes.is_empty()) {
        parts.push(format!("Visual notes: {notes}"));
    }

    parts.join(". ")
}

fn aspect_ratio_for(frame: Option<&StoryboardFrame>) -> String {
    let Some(frame) = frame else {
        return "1:1".to_owned();
    };
    if frame.height <= 0.0 {
        return "1:1".to_owned();
    }

    let ratio = frame.width / frame.height;
    let label = if ratio >= 1.5 {
        "3:2"
    } else if ratio <= 0.8 {
        "4:5"
    } else {
        "1:1"
    };
    label.to_owned()
}

fn prompt_seed(game_id: &str, panel_id: &str, positive: &str, negative: &str, aspect_ratio: &str) -> u64 {
    let digest = Sha256::digest(format!("{game_id}\n{panel_id}\n{aspect_ratio}\n{positive}\n{negative}").as_bytes());
    let mut seed_bytes = [0u8; 8];
    seed_bytes.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(seed_bytes)
}

fn prompt_hash(positive: &str, negative: &str, aspect_ratio: &str, seed: u64) -> String {
    let canonical = format!("positive:{positive}\nnegative:{negative}\naspect_ratio:{aspect_ratio}\nseed:{seed}");
    Sha256::digest(canonical.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn card_reference_for<'a>(art_bible: &'a ArtBible, card_name: &str) -> Option<&'a CardArtReference> {
    let wanted = normalize_card_name(card_name);
    art_bible
        .card_references
        .iter()
        .find(|reference| normalize_card_name(&reference.name) == wanted)
}

fn normalize_card_name(name: &str) -> String {
    name.split("//")
        .next()
        .unwrap_or(name)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn build_references(canon: &CanonLedger, panel: &MangaPanel, art_bible: &ArtBible) -> Vec<PanelReference> {
    let mut references = Vec::new();
    for depiction in &panel.cards_depicted {
        let card = depiction.card.trim();
        if card.is_empty() {
            continue;
        }
        for reference in card_references(art_bible, card) {
            if !references.contains(&reference) {
                references.push(reference);
            }
        }
    }
    for character in &panel.characters {
        let player_name = canon
            .seats
            .iter()
            .find(|seat| seat.seat == character.seat)
            .map(|seat| seat.player_name.as_str())
            .unwrap_or("");
        let reference = PanelReference::Seat {
            seat: character.seat,
            player_name: player_name.to_owned(),
        };
        if !references.contains(&reference) {
            references.push(reference);
        }
    }
    references
}

fn card_references(art_bible: &ArtBible, card: &str) -> Vec<PanelReference> {
    let mut out = vec![PanelReference::Card { card: card.to_owned() }];
    if let Some(reference) = card_reference_for(art_bible, card) {
        out.push(PanelReference::CardRef {
            set: reference.set.clone(),
            collector_number: reference.collector_number.clone().unwrap_or_else(|| "?".to_owned()),
            in_universe: reference.in_universe,
        });
        if let Some(uri) = &reference.image_uri_art_crop {
            out.push(PanelReference::CardArt { uri: uri.clone() });
        }
        if let Some(uri) = &reference.image_uri_normal {
            out.push(PanelReference::CardImage { uri: uri.clone() });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use agent_knights_artifacts::{CardDepiction, DialogueKind, DialogueLine, MangaScene, PanelCharacter, PanelWeight};

    use super::*;

    fn canon_fixture() -> CanonLedger {
        CanonLedger {
            schema: "ak.canon.v1".to_owned(),
            game_id: "game-1".to_owned(),
            cut: agent_knights_artifacts::CutMode::Table,
            source: "fixture".to_owned(),
            title: "Art Test".to_owned(),
            winner: Some(0),
            final_lives: Vec::new(),
            seats: vec![
                SeatInfo {
                    seat: 0,
                    player_name: "Warlord".to_owned(),
                    deck_name: "Kaalia".to_owned(),
                    commander: "Kaalia of the Vast".to_owned(),
                    personality: Some("boisterous".to_owned()),
                },
                SeatInfo {
                    seat: 1,
                    player_name: "Broker".to_owned(),
                    deck_name: "Shilgengar".to_owned(),
                    commander: "Shilgengar, Sire of Famine".to_owned(),
                    personality: None,
                },
            ],
            capabilities: agent_knights_artifacts::SourceCapabilities::default(),
            stats: agent_knights_artifacts::CanonStats::default(),
            beats: Vec::new(),
            messages: Vec::new(),
        }
    }

    fn line(id: &str, kind: DialogueKind, text: &str) -> DialogueLine {
        DialogueLine {
            id: id.to_owned(),
            speaker_seat: None,
            kind,
            text: text.to_owned(),
            message_ref: None,
            beat_refs: Vec::new(),
            evidence_refs: Vec::new(),
        }
    }

    fn panel(id: &str, weight: PanelWeight) -> MangaPanel {
        MangaPanel {
            panel_id: id.to_owned(),
            scene_id: "s1".to_owned(),
            beat_refs: vec!["b1".to_owned()],
            weight,
            setting: format!("Setting for {id} at a crowded commander table"),
            characters: vec![PanelCharacter {
                seat: 0,
                expression: "grinning".to_owned(),
                action: "points across the table".to_owned(),
            }],
            cards_depicted: vec![CardDepiction {
                card: "Blasphemous Act".to_owned(),
                role: "spell_on_stack".to_owned(),
            }],
            narration: vec![line("n1", DialogueKind::Narration, "The table goes quiet.")],
            dialogue: vec![line(
                "d1",
                DialogueKind::Quote,
                "Kaalia, meet the fireplace. Everybody's invited!",
            )],
            sfx: vec![line("s1", DialogueKind::Sfx, "KRAKA-BOOM")],
            visual_notes: Some("Bold speed lines and flying ash".to_owned()),
            dramatized: Vec::new(),
        }
    }

    fn script_fixture() -> MangaScript {
        MangaScript {
            schema: "ak.script.v1".to_owned(),
            game_id: "game-1".to_owned(),
            title: "Art Test".to_owned(),
            scenes: vec![MangaScene {
                id: "s1".to_owned(),
                title: "Scene".to_owned(),
                summary: String::new(),
                beat_ids: vec!["b1".to_owned()],
                panels: vec![
                    panel("p1", PanelWeight::Normal),
                    panel("p2", PanelWeight::Normal),
                    panel("p3", PanelWeight::Splash),
                ],
            }],
        }
    }

    #[test]
    fn art_bible_covers_every_seat_deterministically() {
        let canon = canon_fixture();
        let bible = build_art_bible(&canon);

        assert_eq!(bible, build_art_bible(&canon));
        assert_eq!(bible.schema, "ak.art_bible.v1");
        assert_eq!(bible.game_id, "game-1");
        assert!(!bible.style.is_empty());
        assert!(!bible.palette.is_empty());
        assert_eq!(bible.characters.len(), 2);

        let warlord = &bible.characters[0];
        assert_eq!(warlord.seat, 0);
        assert_eq!(warlord.player_name, "Warlord");
        assert!(warlord.design.contains("Warlord"));
        assert!(warlord.design.contains("Kaalia"));
        assert!(warlord.design.contains("boisterous"));
        assert!(warlord.motifs.contains(&"Kaalia of the Vast".to_owned()));
        assert!(warlord.motifs.contains(&"Kaalia".to_owned()));
        assert!(!warlord.palette.is_empty());

        let broker = &bible.characters[1];
        assert_eq!(broker.seat, 1);
        assert!(broker.design.contains("Broker"));
        assert!(!broker.design.contains("personality"));
    }

    #[test]
    fn prompts_cover_every_panel_with_visual_fields_and_refs() {
        let canon = canon_fixture();
        let script = script_fixture();
        let storyboard = crate::storyboard::build_storyboard(&script);
        let bible = build_art_bible(&canon);
        let prompts = build_panel_prompts(&canon, &script, &storyboard, &bible);

        assert_eq!(prompts, build_panel_prompts(&canon, &script, &storyboard, &bible));
        assert_eq!(prompts.schema, "ak.panel_prompts.v1");
        assert_eq!(prompts.style, bible.style);
        assert_eq!(
            prompts
                .panels
                .iter()
                .map(|prompt| prompt.panel_id.as_str())
                .collect::<Vec<_>>(),
            ["p1", "p2", "p3"]
        );

        for prompt in &prompts.panels {
            assert!(prompt.positive.contains(&bible.style));
            assert!(prompt.positive.contains("Setting for"));
            assert!(prompt.positive.contains("expression: grinning"));
            assert!(prompt.positive.contains("Blasphemous Act"));
            assert!(prompt.positive.contains("Bold speed lines"));
            assert!(prompt.negative.contains("text"));
            assert!(prompt.negative.contains("lettering"));
            assert!(prompt.references.contains(&PanelReference::Card {
                card: "Blasphemous Act".to_owned(),
            }));
            assert!(prompt.references.contains(&PanelReference::Seat {
                seat: 0,
                player_name: "Warlord".to_owned(),
            }));
            assert_eq!(prompt.prompt_hash.len(), 64);
            assert!(prompt.prompt_hash.chars().all(|ch| ch.is_ascii_hexdigit()));
        }

        let first_aspect = &prompts.panels[0].aspect_ratio;
        assert_eq!(first_aspect, "3:2");
        assert_eq!(prompts.panels[2].aspect_ratio, "1:1");
    }

    #[test]
    fn prompts_never_include_lettering_text() {
        let canon = canon_fixture();
        let script = script_fixture();
        let storyboard = crate::storyboard::build_storyboard(&script);
        let bible = build_art_bible(&canon);
        let prompts = build_panel_prompts(&canon, &script, &storyboard, &bible);

        for prompt in &prompts.panels {
            assert!(!prompt.positive.contains("Kaalia, meet the fireplace. Everybody's invited!"));
            assert!(!prompt.positive.contains("The table goes quiet."));
            assert!(!prompt.positive.contains("KRAKA-BOOM"));
        }
    }

    #[test]
    fn hashes_change_when_inputs_change() {
        let canon = canon_fixture();
        let script = script_fixture();
        let storyboard = crate::storyboard::build_storyboard(&script);
        let bible = build_art_bible(&canon);
        let baseline = build_panel_prompts(&canon, &script, &storyboard, &bible);

        let mut edited_script = script.clone();
        edited_script.scenes[0].panels[0].setting = "A moonlit rooftop duel".to_owned();
        let edited_storyboard = crate::storyboard::build_storyboard(&edited_script);
        let edited_prompts = build_panel_prompts(&canon, &edited_script, &edited_storyboard, &bible);
        assert_ne!(edited_prompts.panels[0].prompt_hash, baseline.panels[0].prompt_hash);
        assert_ne!(edited_prompts.panels[0].seed, baseline.panels[0].seed);
        assert_eq!(edited_prompts.panels[1].prompt_hash, baseline.panels[1].prompt_hash);

        let mut edited_bible = bible.clone();
        edited_bible.style = "loose ink sketches on textured paper".to_owned();
        let restyled = build_panel_prompts(&canon, &script, &storyboard, &edited_bible);
        assert_ne!(restyled.panels[0].prompt_hash, baseline.panels[0].prompt_hash);
    }
}
