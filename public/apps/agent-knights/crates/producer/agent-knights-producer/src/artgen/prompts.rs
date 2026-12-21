//! Visual-only reference-sheet and panel prompt composition.

use std::fmt::Write as _;

use agent_knights_artifacts::{ArtBible, CharacterBible, PanelPrompt, PanelReference};

use super::ReferenceSpec;

pub fn panel_card_art_refs(prompt: &PanelPrompt) -> Vec<(String, String)> {
    let mut current_card: Option<&str> = None;
    let mut entries: Vec<(String, String, bool)> = Vec::new();
    for reference in &prompt.references {
        match reference {
            PanelReference::Card { card } => current_card = Some(card.as_str()),
            PanelReference::CardArt { uri } => {
                if let Some(card) = current_card {
                    upsert_card_ref(&mut entries, card, uri, true);
                }
            }
            PanelReference::CardImage { uri } => {
                if let Some(card) = current_card {
                    upsert_card_ref(&mut entries, card, uri, false);
                }
            }
            PanelReference::Seat { .. } | PanelReference::CardRef { .. } => {}
        }
    }
    entries.into_iter().map(|(card, uri, _)| (card, uri)).collect()
}

pub fn upsert_card_ref(entries: &mut Vec<(String, String, bool)>, card: &str, uri: &str, is_art_crop: bool) {
    if let Some(existing) = entries.iter_mut().find(|(existing, _, _)| existing == card) {
        if is_art_crop || !existing.2 {
            existing.1 = uri.to_owned();
            existing.2 = is_art_crop;
        }
    } else {
        entries.push((card.to_owned(), uri.to_owned(), is_art_crop));
    }
}

pub fn compose_reference_prompt(spec: &ReferenceSpec, labels: &[String]) -> String {
    let mut prompt = String::new();
    if !labels.is_empty() {
        let list = labels
            .iter()
            .enumerate()
            .map(|(index, label)| format!("[{}] {label}", index + 1))
            .collect::<Vec<_>>()
            .join("; ");
        let _ = writeln!(prompt, "Attached reference images in order: {list}.");
    }
    let _ = writeln!(prompt, "{}", spec.prompt.trim());
    if !spec.negative_prompt.trim().is_empty() {
        let _ = writeln!(prompt, "Avoid/negative: {}.", spec.negative_prompt.trim());
    }
    prompt
}

pub fn compose_panel_prompt(prompt: &PanelPrompt, labels: &[String]) -> String {
    let mut text = String::new();
    let _ = writeln!(
        text,
        "Draw a single textless black-and-white manga panel for a Magic: The Gathering Commander game adaptation."
    );
    let _ = writeln!(text, "Aspect ratio: {}.", prompt.aspect_ratio);
    let _ = writeln!(
        text,
        "Strictly monochrome black-and-white manga ink art: use only black ink, white paper, and grey screentone. Translate all colors from attached references into black/white/grey; no color, no colored glow, no colored accents, no sepia. Any literal Magic card artwork or card imagery that appears in the panel must also be rendered as black-and-white manga ink/screentone, never in color."
    );
    if !labels.is_empty() {
        let list = labels
            .iter()
            .enumerate()
            .map(|(index, label)| format!("[{}] {label}", index + 1))
            .collect::<Vec<_>>()
            .join("; ");
        let _ = writeln!(
            text,
            "Attached reference images in order: {list}. Use the style sheet for consistent rendering, the character sheets for identity and costume consistency, and the card art as visual reference for named cards as they appear in-world (do not draw card frames, card text, or logos)."
        );
    }
    let _ = writeln!(text, "{}", prompt.positive.trim());
    let _ = writeln!(
        text,
        "Fill the entire frame with illustration edge to edge; no panel border or gutter (the composer adds those)."
    );
    if !prompt.negative.trim().is_empty() {
        let _ = writeln!(text, "Avoid/negative: {}.", prompt.negative.trim());
    }
    text
}

pub fn style_sheet_prompt(art_bible: &ArtBible) -> String {
    let mut prompt = String::new();
    let _ = writeln!(
        prompt,
        "Create a black-and-white manga visual style and character lineup reference sheet for an Agent Knights Commander game adaptation."
    );
    let _ = writeln!(prompt, "Style: {}.", art_bible.style.trim());
    if !art_bible.palette.is_empty() {
        let _ = writeln!(
            prompt,
            "Palette intent (render strictly in grayscale ink/screentone tones): {}.",
            art_bible.palette.join(", ")
        );
    }
    let _ = writeln!(
        prompt,
        "Strictly monochrome output: black ink, white paper, grey screentone only. No color, no colored glow, no colored accents, no sepia."
    );
    let _ = writeln!(prompt, "Characters:");
    for character in &art_bible.characters {
        let motifs = if character.motifs.is_empty() {
            String::new()
        } else {
            format!(" Motifs: {}.", character.motifs.join(", "))
        };
        let _ = writeln!(
            prompt,
            "- {} (seat {}): {}.{}",
            character.player_name, character.seat, character.design, motifs
        );
    }
    if !art_bible.card_references.is_empty() {
        let _ = writeln!(
            prompt,
            "The attached images are canonical in-universe Magic card illustrations for each character's commander or signature cards; translate their silhouettes, costumes, props, and motifs into original black-and-white manga designs. Do not copy card frames, card text, logos, or watermarks."
        );
    }
    let _ = writeln!(
        prompt,
        "Layout: full-body lineup of all characters on a shared ground line, consistent proportions, bold ink linework, dynamic shonen staging, screentone shading."
    );
    let _ = writeln!(prompt, "Output one clean reference illustration.");
    prompt
}

pub fn character_sheet_prompt(character: &CharacterBible) -> String {
    let mut prompt = String::new();
    let _ = writeln!(
        prompt,
        "Create a black-and-white manga character reference sheet for {}, a Commander player character in an Agent Knights game.",
        character.player_name
    );
    let _ = writeln!(prompt, "Design: {}.", character.design);
    if !character.palette.is_empty() {
        let _ = writeln!(
            prompt,
            "Palette intent (render strictly in grayscale ink/screentone tones): {}.",
            character.palette.join(", ")
        );
    }
    let _ = writeln!(
        prompt,
        "Strictly monochrome output: black ink, white paper, grey screentone only. No color, no colored glow, no colored accents, no sepia."
    );
    if !character.motifs.is_empty() {
        let _ = writeln!(prompt, "Motifs: {}.", character.motifs.join(", "));
    }
    let _ = writeln!(
        prompt,
        "The attached card illustration is the canonical in-universe visual anchor for their commander/signature card; translate its silhouette, costume, props, and motifs into an original manga character design. Do not copy the card frame, card text, logos, or watermarks."
    );
    let _ = writeln!(
        prompt,
        "Layout: one sheet showing full-body front, three-quarter, and action pose views plus expressive face close-ups; consistent design and proportions; bold ink linework, screentone shading."
    );
    let _ = writeln!(prompt, "Output one clean reference illustration.");
    prompt
}
