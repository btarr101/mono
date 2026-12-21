use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use agent_knights_artifacts::{
    Beat, BeatKind, CanonLedger, CardDepiction, CutMode, DialogueKind, DialogueLine, Fact, FactClass, MangaPanel, MangaScene,
    MangaScript, PanelCharacter, PanelWeight, QuoteMessage, SCHEMA_VERSION, SeatInfo, StoryTreatment, TreatmentChapter,
    VisibilityChannel,
};

/// Text-generation port for future LLM adapters. The deterministic impl is the
/// POC default; fixture impl lets tests inject/verify script/treatment handling.
pub trait TextModel {
    fn treatment(&self, canon: &CanonLedger, page_budget: u32) -> StoryTreatment;
    fn script(&self, canon: &CanonLedger, treatment: &StoryTreatment) -> MangaScript;
}

/// POC default `TextModel`: delegates to the deterministic rule-based builders.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeterministicTextModel;

impl TextModel for DeterministicTextModel {
    fn treatment(&self, canon: &CanonLedger, page_budget: u32) -> StoryTreatment { build_treatment(canon, page_budget) }

    fn script(&self, canon: &CanonLedger, treatment: &StoryTreatment) -> MangaScript { build_manga_script(canon, treatment) }
}

/// Test `TextModel` that returns fixed overrides when set and otherwise falls
/// back to the deterministic builders.
#[derive(Clone, Debug, Default)]
pub struct FixtureTextModel {
    pub treatment_override: Option<StoryTreatment>,
    pub script_override: Option<MangaScript>,
}

impl TextModel for FixtureTextModel {
    fn treatment(&self, canon: &CanonLedger, page_budget: u32) -> StoryTreatment {
        match &self.treatment_override {
            Some(treatment) => treatment.clone(),
            None => build_treatment(canon, page_budget),
        }
    }

    fn script(&self, canon: &CanonLedger, treatment: &StoryTreatment) -> MangaScript {
        match &self.script_override {
            Some(script) => script.clone(),
            None => build_manga_script(canon, treatment),
        }
    }
}

pub fn build_treatment(canon: &CanonLedger, page_budget: u32) -> StoryTreatment {
    let mut chosen_ids = BTreeSet::new();
    let mut selected = Vec::new();

    for beat in &canon.beats {
        if matches_required_beat(beat.kind) && chosen_ids.insert(beat.id.clone()) {
            selected.push(beat);
        }
    }

    // Dense pages need enough panels to tell the whole board-state story.
    let target_count = (page_budget as usize).saturating_mul(4).clamp(4, 64);
    if selected.len() < target_count {
        let mut ranked = canon
            .beats
            .iter()
            .filter(|beat| !chosen_ids.contains(&beat.id))
            .collect::<Vec<_>>();
        ranked.sort_by(|a, b| {
            b.significance
                .cmp(&a.significance)
                .then_with(|| a.seq_start.cmp(&b.seq_start))
                .then_with(|| a.seq_end.cmp(&b.seq_end))
                .then_with(|| a.id.cmp(&b.id))
        });
        for beat in ranked.into_iter().take(target_count - selected.len()) {
            if chosen_ids.insert(beat.id.clone()) {
                selected.push(beat);
            }
        }
    }

    selected.sort_by(|a, b| (a.seq_start, a.seq_end, &a.id).cmp(&(b.seq_start, b.seq_end, &b.id)));

    let selected_beat_ids = selected.iter().map(|beat| beat.id.clone()).collect::<Vec<_>>();
    let chapters = build_chapters(&selected);

    let winner_name = canon.winner.map(|seat| seat_name(&canon.seats, seat));
    let winner_life = canon.winner.and_then(|winner| {
        canon
            .final_lives
            .iter()
            .find(|entry| entry.seat == winner)
            .map(|entry| entry.life)
    });
    let max_round = canon.beats.iter().map(|beat| beat.round).max().unwrap_or(0);
    let seat_names = canon.seats.iter().map(|seat| seat.player_name.as_str()).collect::<Vec<_>>();
    let seats_phrase = join_human_list(&seat_names);
    let round_word = number_word(max_round as usize);
    let logline = match (winner_name, winner_life) {
        (Some(winner), Some(life)) => {
            format!("A {round_word}-round Commander game among {seats_phrase} ends with {winner} winning at {life} life.")
        }
        (Some(winner), None) => format!("A {round_word}-round Commander game among {seats_phrase} ends with {winner} winning."),
        (None, _) => format!("A {round_word}-round Commander game among {seats_phrase} ends without a recorded winner."),
    };

    StoryTreatment {
        schema: format!("ak.treatment.v{SCHEMA_VERSION}"),
        game_id: canon.game_id.clone(),
        title: canon.title.clone(),
        logline,
        page_budget,
        chapters,
        selected_beat_ids,
    }
}

fn matches_required_beat(kind: BeatKind) -> bool {
    match kind {
        BeatKind::Opening | BeatKind::Elimination => true,
        BeatKind::Spell | BeatKind::Combat | BeatKind::Talk | BeatKind::Setup | BeatKind::Background | BeatKind::Other => false,
    }
}

fn build_chapters(selected: &[&Beat]) -> Vec<TreatmentChapter> {
    if selected.is_empty() {
        return Vec::new();
    }
    let chapter_count = if selected.len() >= 12 {
        4
    } else if selected.len() >= 6 {
        3
    } else {
        selected.len().min(3)
    };
    let titles = match chapter_count {
        1 => vec!["Act I — Opening moves"],
        2 => vec!["Act I — Opening moves", "Act II — Endgame"],
        3 => vec!["Act I — Opening moves", "Act II — Turning point", "Act III — Endgame"],
        _ => vec![
            "Act I — Opening moves",
            "Act II — Escalation",
            "Act III — Turning point",
            "Act IV — Endgame",
        ],
    };

    let mut chapters = Vec::new();
    for (index, title) in titles.iter().enumerate() {
        let start = index * selected.len() / chapter_count;
        let end = (index + 1) * selected.len() / chapter_count;
        let chunk = &selected[start..end];
        let beat_ids = chunk.iter().map(|beat| beat.id.clone()).collect::<Vec<_>>();
        let beat_titles = chunk.iter().map(|beat| beat.title.as_str()).collect::<Vec<_>>();
        let summary = format!("Covers: {}.", beat_titles.join("; "));
        chapters.push(TreatmentChapter {
            id: format!("ch{}", index + 1),
            title: (*title).to_owned(),
            summary,
            beat_ids,
        });
    }
    chapters
}

fn join_human_list(items: &[&str]) -> String {
    match items {
        [] => "no seats".to_owned(),
        [only] => (*only).to_owned(),
        [first, second] => format!("{first} and {second}"),
        _ => {
            let mut out = String::new();
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                if index + 1 == items.len() {
                    out.push_str("and ");
                }
                out.push_str(item);
            }
            out
        }
    }
}

fn number_word(value: usize) -> String {
    match value {
        0 => "zero".to_owned(),
        1 => "one".to_owned(),
        2 => "two".to_owned(),
        3 => "three".to_owned(),
        4 => "four".to_owned(),
        5 => "five".to_owned(),
        6 => "six".to_owned(),
        7 => "seven".to_owned(),
        8 => "eight".to_owned(),
        9 => "nine".to_owned(),
        10 => "ten".to_owned(),
        11 => "eleven".to_owned(),
        12 => "twelve".to_owned(),
        other => other.to_string(),
    }
}

struct ScriptIndex<'a> {
    last_beat_id: Option<&'a str>,
    message_map: HashMap<u64, &'a QuoteMessage>,
    elimination_seqs: BTreeMap<usize, u64>,
    known_cards: HashSet<String>,
    commander_cards: HashSet<String>,
}

pub fn build_manga_script(canon: &CanonLedger, treatment: &StoryTreatment) -> MangaScript {
    let beat_map = canon
        .beats
        .iter()
        .map(|beat| (beat.id.as_str(), beat))
        .collect::<HashMap<_, _>>();
    let message_map = canon
        .messages
        .iter()
        .map(|message| (message.message_id, message))
        .collect::<HashMap<_, _>>();
    let elimination_seqs = collect_elimination_seqs(canon);
    let known_cards = known_card_names(canon);
    let commander_cards = canon
        .seats
        .iter()
        .map(|seat| seat.commander.to_lowercase())
        .filter(|commander| !commander.is_empty())
        .collect::<HashSet<_>>();
    let last_beat_id = treatment
        .selected_beat_ids
        .last()
        .cloned()
        .or_else(|| treatment.chapters.last().and_then(|chapter| chapter.beat_ids.last().cloned()));
    let index = ScriptIndex {
        last_beat_id: last_beat_id.as_deref(),
        message_map,
        elimination_seqs,
        known_cards,
        commander_cards,
    };

    let mut scenes = Vec::new();
    for (scene_index, chapter) in treatment.chapters.iter().enumerate() {
        let scene_number = scene_index + 1;
        let scene_id = format!("scene-{scene_number}");
        let beats = chapter
            .beat_ids
            .iter()
            .filter_map(|beat_id| beat_map.get(beat_id.as_str()).copied())
            .collect::<Vec<_>>();
        let mut panels = Vec::new();
        for (panel_index, beat) in beats.iter().enumerate() {
            panels.push(build_panel(canon, beat, &scene_id, scene_number, panel_index + 1, &index));
        }
        scenes.push(MangaScene {
            id: scene_id,
            title: chapter.title.clone(),
            summary: chapter.summary.clone(),
            beat_ids: beats.iter().map(|beat| beat.id.clone()).collect(),
            panels,
        });
    }

    // Adjacent beats share message-id windows, so the same quote can be picked
    // twice; keep only the first appearance in reading order.
    let mut seen_quotes = BTreeSet::new();
    for scene in &mut scenes {
        for panel in &mut scene.panels {
            panel.dialogue.retain(|line| match line.message_ref {
                Some(message_id) => seen_quotes.insert(message_id),
                None => true,
            });
            for (index, line) in panel.dialogue.iter_mut().enumerate() {
                line.id = format!("d-{}-{}", panel.panel_id, index + 1);
            }
        }
    }

    MangaScript {
        schema: format!("ak.script.v{SCHEMA_VERSION}"),
        game_id: canon.game_id.clone(),
        title: treatment.title.clone(),
        scenes,
    }
}

fn collect_elimination_seqs(canon: &CanonLedger) -> BTreeMap<usize, u64> {
    let mut seqs = BTreeMap::new();
    for beat in &canon.beats {
        if beat.kind == BeatKind::Elimination
            && let Some(seat) = beat.actors.first().copied()
        {
            let entry = seqs.entry(seat).or_insert(beat.seq_start);
            *entry = (*entry).min(beat.seq_start);
        }
    }
    seqs
}

fn build_panel(
    canon: &CanonLedger,
    beat: &Beat,
    scene_id: &str,
    scene_number: usize,
    panel_number: usize,
    index: &ScriptIndex<'_>,
) -> MangaPanel {
    let panel_id = format!("p-{scene_number}-{panel_number}");
    let is_final = index.last_beat_id == Some(beat.id.as_str());
    let weight = panel_weight(beat, is_final);
    let setting = panel_setting(beat);
    let characters = panel_characters(canon, beat, &index.elimination_seqs);
    let cards_depicted = beat
        .cards
        .iter()
        .enumerate()
        .map(|(index, card)| CardDepiction {
            card: card.clone(),
            role: card_role(beat.kind, index).to_owned(),
        })
        .collect();

    let allowed_cards = allowed_cards_for_beat(beat, &index.commander_cards);
    let mut narration = build_narration(beat, &panel_id);
    if canon.cut == CutMode::DirectorsCut {
        narration.extend(build_inner_monologue(beat, &panel_id, &index.known_cards, &allowed_cards));
    }

    let dialogue = build_quote_dialogue(canon, beat, &panel_id, &index.message_map, &index.known_cards, &allowed_cards);

    let mut sfx = Vec::new();
    let mut dramatized = Vec::new();
    if let Some(text) = sfx_for(beat, panel_number) {
        sfx.push(DialogueLine {
            id: format!("s-{panel_id}-1"),
            speaker_seat: None,
            kind: DialogueKind::Sfx,
            text: text.to_owned(),
            message_ref: None,
            beat_refs: vec![beat.id.clone()],
            evidence_refs: Vec::new(),
        });
        dramatized.push("sfx".to_owned());
    }

    let visual_notes = Some(build_visual_notes(beat));

    MangaPanel {
        panel_id,
        scene_id: scene_id.to_owned(),
        beat_refs: vec![beat.id.clone()],
        weight,
        setting,
        characters,
        cards_depicted,
        narration,
        dialogue,
        sfx,
        visual_notes,
        dramatized,
    }
}

fn panel_weight(beat: &Beat, is_final: bool) -> PanelWeight {
    // Only the final beat gets a full-page splash; splitting every elimination
    // into its own page turned the storyboard into a stack of full-page panels.
    if is_final {
        return PanelWeight::Splash;
    }
    match beat.kind {
        BeatKind::Elimination => PanelWeight::Climax,
        BeatKind::Opening => PanelWeight::Low,
        BeatKind::Spell | BeatKind::Combat => {
            if beat.significance >= 125 {
                PanelWeight::Climax
            } else {
                PanelWeight::Normal
            }
        }
        BeatKind::Talk | BeatKind::Setup | BeatKind::Background | BeatKind::Other => {
            if beat.significance >= 125 {
                PanelWeight::Climax
            } else if beat.significance >= 85 {
                PanelWeight::Normal
            } else {
                PanelWeight::Low
            }
        }
    }
}

fn panel_setting(beat: &Beat) -> String {
    match &beat.phase {
        Some(phase) => format!("Round {}, Turn {} — {}; {}", beat.round, beat.turn, phase, beat.title),
        None => format!("Round {}, Turn {}; {}", beat.round, beat.turn, beat.title),
    }
}

fn panel_characters(canon: &CanonLedger, beat: &Beat, elimination_seqs: &BTreeMap<usize, u64>) -> Vec<PanelCharacter> {
    let mut seen = BTreeSet::new();
    let mut characters = Vec::new();
    for seat in &beat.actors {
        if !seen.insert(*seat) {
            continue;
        }
        if let Some(eliminated_at) = elimination_seqs.get(seat)
            && beat.seq_start > *eliminated_at
        {
            continue;
        }
        let name = seat_name(&canon.seats, *seat);
        let (expression, action) = match beat.kind {
            BeatKind::Opening => ("composed", format!("{name} takes a seat at the table")),
            BeatKind::Spell => ("focused", format!("{name} casts a spell")),
            BeatKind::Combat => ("fierce", format!("{name} fights in combat")),
            BeatKind::Elimination => ("staggered", format!("{name} staggers")),
            BeatKind::Talk => ("engaged", format!("{name} speaks across the table")),
            BeatKind::Setup => ("settled", format!("{name} prepares the table")),
            BeatKind::Background => ("watchful", format!("{name} watches the table")),
            BeatKind::Other => ("attentive", format!("{name} stays at the table")),
        };
        characters.push(PanelCharacter {
            seat: *seat,
            expression: expression.to_owned(),
            action,
        });
    }
    characters
}

fn card_role(kind: BeatKind, index: usize) -> &'static str {
    match kind {
        BeatKind::Opening => "commander",
        BeatKind::Spell => {
            if index == 0 {
                "spell_on_stack"
            } else {
                "target"
            }
        }
        BeatKind::Combat => "attacker",
        BeatKind::Elimination => "battlefield",
        BeatKind::Talk | BeatKind::Setup | BeatKind::Background | BeatKind::Other => "permanent",
    }
}

fn is_grounded_fact(class: FactClass) -> bool {
    match class {
        FactClass::Observed | FactClass::Derived => true,
        FactClass::Reported | FactClass::Editorial | FactClass::Unknown => false,
    }
}

fn is_board_state_fact(fact: &Fact) -> bool { fact.evidence.iter().any(|entry| entry.starts_with("derived:board_state:")) }

/// Strip exporter/debug parentheticals that are not for readers.
fn reader_statement(statement: &str) -> String {
    let cleaned = statement
        .replace(" (amount not present in this export)", "")
        .replace("creature(s)", "creatures")
        .replace(" (owner unknown)", "");
    reader_safe_text(&cleaned)
}

fn is_unrenderable(ch: char) -> bool {
    let code = ch as u32;
    matches!(code, 0x200D | 0xFE0E | 0xFE0F | 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF)
}

/// Emoji and symbol pictographs render as tofu boxes in the page fonts.
fn reader_safe_text(text: &str) -> String {
    if !text.chars().any(is_unrenderable) {
        return text.to_owned();
    }
    let cleaned = text.chars().filter(|ch| !is_unrenderable(*ch)).collect::<String>();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn build_narration(beat: &Beat, panel_id: &str) -> Vec<DialogueLine> {
    let grounded = beat
        .facts
        .iter()
        .filter(|fact| {
            is_grounded_fact(fact.class)
                && !is_board_state_fact(fact)
                // Full seat personality blurbs are reference material, not panel copy.
                && !fact.statement.contains("table personality:")
        })
        .collect::<Vec<_>>();
    let board_state = beat
        .facts
        .iter()
        .filter(|fact| is_grounded_fact(fact.class) && is_board_state_fact(fact))
        .collect::<Vec<_>>();
    if grounded.is_empty() && board_state.is_empty() {
        return Vec::new();
    }

    let mut texts = Vec::new();
    if grounded.len() <= 2 {
        for fact in &grounded {
            texts.push((reader_statement(&fact.statement), fact.evidence.clone()));
        }
    } else {
        texts.push((reader_statement(&grounded[0].statement), grounded[0].evidence.clone()));
        let statement = grounded[1..]
            .iter()
            .map(|fact| reader_statement(&fact.statement))
            .collect::<Vec<_>>()
            .join(" ");
        let mut evidence = Vec::new();
        for fact in &grounded[1..] {
            for entry in &fact.evidence {
                if !evidence.contains(entry) {
                    evidence.push(entry.clone());
                }
            }
        }
        texts.push((statement, evidence));
    }
    for fact in &board_state {
        texts.push((fact.statement.replacen("Board state — ", "Board: ", 1), fact.evidence.clone()));
    }

    texts
        .into_iter()
        .enumerate()
        .map(|(index, (text, evidence))| DialogueLine {
            id: format!("n-{panel_id}-{}", index + 1),
            speaker_seat: None,
            kind: DialogueKind::Narration,
            text,
            message_ref: None,
            beat_refs: vec![beat.id.clone()],
            evidence_refs: evidence,
        })
        .collect()
}

fn known_card_names(canon: &CanonLedger) -> HashSet<String> {
    let mut known = canon
        .seats
        .iter()
        .map(|seat| seat.commander.to_lowercase())
        .filter(|commander| !commander.is_empty())
        .collect::<HashSet<_>>();
    for beat in &canon.beats {
        for card in &beat.cards {
            let card = card.to_lowercase();
            if !card.is_empty() {
                known.insert(card);
            }
        }
    }
    known
}

fn allowed_cards_for_beat(beat: &Beat, commander_cards: &HashSet<String>) -> HashSet<String> {
    let mut allowed = commander_cards.clone();
    for card in &beat.cards {
        allowed.insert(card.to_lowercase());
    }
    allowed
}

fn mentions_ungrounded_card(text: &str, known_cards: &HashSet<String>, allowed_cards: &HashSet<String>) -> bool {
    let lower = text.to_lowercase();
    known_cards
        .iter()
        .any(|card| !allowed_cards.contains(card) && lower.contains(card))
}

fn build_inner_monologue(
    beat: &Beat,
    panel_id: &str,
    known_cards: &HashSet<String>,
    allowed_cards: &HashSet<String>,
) -> Vec<DialogueLine> {
    beat.facts
        .iter()
        .filter(|fact| {
            fact.class == FactClass::Reported
                && fact.channel == Some(VisibilityChannel::PrivateCommentary)
                && !mentions_ungrounded_card(&fact.statement, known_cards, allowed_cards)
        })
        .enumerate()
        .map(|(index, fact)| {
            let speaker_seat = speaker_from_evidence(&fact.evidence).or_else(|| beat.actors.first().copied());
            DialogueLine {
                id: format!("m-{panel_id}-{}", index + 1),
                speaker_seat,
                kind: DialogueKind::InnerMonologue,
                text: fact.statement.clone(),
                message_ref: None,
                beat_refs: vec![beat.id.clone()],
                evidence_refs: fact.evidence.clone(),
            }
        })
        .collect()
}

fn speaker_from_evidence(evidence: &[String]) -> Option<usize> {
    for entry in evidence {
        if let Some(rest) = entry.strip_prefix("private_thought:seat")
            && let Some((seat, _)) = rest.split_once(':')
            && let Ok(seat) = seat.parse::<usize>()
        {
            return Some(seat);
        }
    }
    None
}

fn build_quote_dialogue(
    canon: &CanonLedger,
    beat: &Beat,
    panel_id: &str,
    message_map: &HashMap<u64, &QuoteMessage>,
    known_cards: &HashSet<String>,
    allowed_cards: &HashSet<String>,
) -> Vec<DialogueLine> {
    let actor_names = beat
        .actors
        .iter()
        .map(|seat| seat_name(&canon.seats, *seat).to_lowercase())
        .collect::<Vec<_>>();
    let card_names = beat.cards.iter().map(|card| card.to_lowercase()).collect::<Vec<_>>();

    let mut scored = beat
        .message_ids
        .iter()
        .filter_map(|message_id| {
            let message = message_map.get(message_id)?;
            if mentions_ungrounded_card(&message.text, known_cards, allowed_cards) {
                return None;
            }
            let text_lower = message.text.to_lowercase();
            let speaker_actor = beat.actors.contains(&message.seat);
            let mentions_actor = actor_names.iter().any(|name| !name.is_empty() && text_lower.contains(name));
            let mentions_card = card_names.iter().any(|card| !card.is_empty() && text_lower.contains(card));
            let score = message_score(beat.kind, speaker_actor, mentions_actor, mentions_card);
            Some((score, (*message).clone()))
        })
        .collect::<Vec<_>>();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.message_id.cmp(&b.1.message_id)));
    scored.truncate(2);
    scored.sort_by_key(|(_, message)| message.message_id);

    scored
        .into_iter()
        .enumerate()
        .map(|(index, (_, message))| DialogueLine {
            id: format!("d-{panel_id}-{}", index + 1),
            speaker_seat: Some(message.seat),
            kind: DialogueKind::Quote,
            text: reader_safe_text(&message.text),
            message_ref: Some(message.message_id),
            beat_refs: vec![beat.id.clone()],
            evidence_refs: vec![format!("message:{}", message.message_id)],
        })
        .collect()
}

fn message_score(kind: BeatKind, speaker_actor: bool, mentions_actor: bool, mentions_card: bool) -> i64 {
    let mut score = 0i64;
    match kind {
        BeatKind::Spell => {
            if speaker_actor {
                score += 120;
            }
            if mentions_card {
                score += 60;
            }
            if mentions_actor {
                score += 30;
            }
        }
        BeatKind::Combat => {
            if speaker_actor {
                score += 60;
            }
            if mentions_actor {
                score += 60;
            }
            if mentions_card {
                score += 40;
            }
        }
        BeatKind::Elimination => {
            if mentions_actor {
                score += 120;
            }
            if mentions_card {
                score += 40;
            }
            if speaker_actor {
                score += 20;
            }
        }
        BeatKind::Opening | BeatKind::Talk | BeatKind::Setup | BeatKind::Background | BeatKind::Other => {
            if speaker_actor {
                score += 30;
            }
            if mentions_actor {
                score += 20;
            }
            if mentions_card {
                score += 20;
            }
        }
    }
    score
}

const SPELL_SFX: [&str; 8] = [
    "FWOOSH!", "WHOOSH!", "SHWOOM!", "KRAKA!", "FWOOM!", "ZAP!", "SHING!", "BZWOOM!",
];
const COMBAT_SFX: [&str; 8] = [
    "KRAKA-BOOM!",
    "THWACK!",
    "SLASH!",
    "CRUNCH!",
    "BAM!",
    "WHAM!",
    "BOOM!",
    "SMASH!",
];
const ELIMINATION_SFX: [&str; 6] = ["K.O.!!", "GAAAH!", "KA-BOOM!", "THUD!", "CRASH!", "DOOM!"];

fn sfx_for(beat: &Beat, panel_number: usize) -> Option<&'static str> {
    let pool: &[&'static str] = match beat.kind {
        // Keep SFX for big spells only; every small cast shouting gets old fast.
        BeatKind::Spell if beat.significance < 119 => return None,
        BeatKind::Spell => &SPELL_SFX,
        BeatKind::Combat => &COMBAT_SFX,
        BeatKind::Elimination => &ELIMINATION_SFX,
        BeatKind::Opening | BeatKind::Talk | BeatKind::Setup | BeatKind::Background | BeatKind::Other => return None,
    };
    let seed = (beat.seq_start as usize)
        .wrapping_add((beat.significance as usize).wrapping_mul(7))
        .wrapping_add(beat.cards.len().wrapping_mul(13))
        .wrapping_add((beat.round as usize).wrapping_mul(5))
        .wrapping_add(panel_number.wrapping_mul(3));
    Some(pool[seed % pool.len()])
}

fn build_visual_notes(beat: &Beat) -> String {
    let base = match beat.kind {
        BeatKind::Opening => "Wide establishing shot of the Commander table.",
        BeatKind::Spell => "Focus on the spell effect as the stack resolves across the table.",
        BeatKind::Combat => "Dynamic combat framing with attackers charging and impact lines.",
        BeatKind::Elimination => "Dramatic low-angle exit as the eliminated player's board collapses.",
        BeatKind::Talk => "Conversational framing across the table.",
        BeatKind::Setup => "Table setup establishing shot.",
        BeatKind::Background => "Quiet table background beat.",
        BeatKind::Other => "Neutral table view.",
    };
    match beat.cards.first() {
        Some(card) => format!("{base} Featured card: {card}."),
        None => format!("{base} Beat: {}.", beat.title),
    }
}

fn seat_name(seats: &[SeatInfo], seat: usize) -> String {
    seats
        .iter()
        .find(|info| info.seat == seat)
        .map(|info| info.player_name.clone())
        .unwrap_or_else(|| format!("Seat {seat}"))
}

pub fn treatment_markdown(treatment: &StoryTreatment) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {} — Story treatment\n\n", treatment.title));
    out.push_str(&format!("- Schema: `{}`\n", treatment.schema));
    out.push_str(&format!("- Game: `{}`\n", treatment.game_id));
    out.push_str(&format!("- Logline: {}\n", treatment.logline));
    out.push_str(&format!("- Page budget: {}\n", treatment.page_budget));
    out.push_str(&format!("- Selected beats: {}\n", treatment.selected_beat_ids.len()));
    for chapter in &treatment.chapters {
        out.push_str(&format!("\n## {} — {}\n\n", chapter.id, chapter.title));
        out.push_str(&format!("{}\n\n", chapter.summary));
        for beat_id in &chapter.beat_ids {
            out.push_str(&format!("- `{beat_id}`\n"));
        }
    }
    out
}

pub fn script_markdown(script: &MangaScript) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {} — Manga script\n\n", script.title));
    out.push_str(&format!("- Schema: `{}`\n", script.schema));
    out.push_str(&format!("- Game: `{}`\n", script.game_id));
    for scene in &script.scenes {
        out.push_str(&format!("\n## {} — {}\n\n", scene.id, scene.title));
        out.push_str(&format!("{}\n", scene.summary));
        out.push_str(&format!(
            "- Beats: {}\n",
            scene
                .beat_ids
                .iter()
                .map(|beat_id| format!("`{beat_id}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        for panel in &scene.panels {
            out.push_str(&format!("\n### {} ({:?})\n\n", panel.panel_id, panel.weight));
            out.push_str(&format!(
                "- Beat refs: {}\n",
                panel
                    .beat_refs
                    .iter()
                    .map(|beat_ref| format!("`{beat_ref}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            out.push_str(&format!("- Setting: {}\n", panel.setting));
            if !panel.characters.is_empty() {
                let characters = panel
                    .characters
                    .iter()
                    .map(|character| format!("seat {} {} ({})", character.seat, character.action, character.expression))
                    .collect::<Vec<_>>()
                    .join("; ");
                out.push_str(&format!("- Characters: {characters}\n"));
            }
            if !panel.cards_depicted.is_empty() {
                let cards = panel
                    .cards_depicted
                    .iter()
                    .map(|card| format!("{} ({})", card.card, card.role))
                    .collect::<Vec<_>>()
                    .join(", ");
                out.push_str(&format!("- Cards: {cards}\n"));
            }
            if let Some(notes) = &panel.visual_notes {
                out.push_str(&format!("- Visual notes: {notes}\n"));
            }
            for line in &panel.narration {
                out.push_str(&format!("- Narration `{}` [{:?}]: {}", line.id, line.kind, line.text));
                if !line.evidence_refs.is_empty() {
                    out.push_str(&format!(" (evidence: {})", line.evidence_refs.join(", ")));
                }
                out.push('\n');
            }
            for line in &panel.dialogue {
                out.push_str(&format!(
                    "- Dialogue `{}` [{:?}, seat {:?}]: {}",
                    line.id, line.kind, line.speaker_seat, line.text
                ));
                if let Some(message_ref) = line.message_ref {
                    out.push_str(&format!(" (message #{message_ref})"));
                }
                out.push('\n');
            }
            for line in &panel.sfx {
                out.push_str(&format!("- SFX `{}`: {}\n", line.id, line.text));
            }
            if !panel.dramatized.is_empty() {
                out.push_str(&format!("- Dramatized: {}\n", panel.dramatized.join(", ")));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::canon::CanonOptions;

    fn archive_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/history/game-warlord-broker-sentinel-instigator")
    }

    fn table_canon() -> CanonLedger {
        crate::canon::load_archive_canon(&archive_dir(), &CanonOptions { directors_cut: false }).unwrap()
    }

    fn directors_canon() -> CanonLedger {
        crate::canon::load_archive_canon(&archive_dir(), &CanonOptions { directors_cut: true }).unwrap()
    }

    #[test]
    fn treatment_selects_grounded_beats_in_order() {
        let canon = table_canon();
        let treatment = build_treatment(&canon, 16);
        assert_eq!(treatment.page_budget, 16);
        assert!(treatment.logline.contains("Broker"));
        assert!(treatment.logline.contains("Commander game"));
        assert_eq!(treatment.selected_beat_ids.len(), canon.beats.len());

        let beat_map = canon
            .beats
            .iter()
            .map(|beat| (beat.id.as_str(), beat))
            .collect::<HashMap<_, _>>();
        let selected = treatment
            .selected_beat_ids
            .iter()
            .map(|id| beat_map.get(id.as_str()).unwrap_or_else(|| panic!("unknown beat {id}")))
            .collect::<Vec<_>>();
        for pair in selected.windows(2) {
            assert!(pair[0].seq_start <= pair[1].seq_start);
        }
        for seq in [1905, 2730, 3132] {
            assert!(
                selected
                    .iter()
                    .any(|beat| beat.kind == BeatKind::Elimination && beat.seq_start == seq)
            );
        }
        assert!(selected.iter().any(|beat| beat.title.contains("Blasphemous Act")));
        assert!(selected.iter().any(|beat| beat.title.contains("Vona's Hunger")));
        assert!(selected.iter().any(|beat| beat.title.contains("Serra's Emissary")));

        assert!((3..=4).contains(&treatment.chapters.len()));
        let chapter_ids = treatment
            .chapters
            .iter()
            .flat_map(|chapter| chapter.beat_ids.iter().cloned())
            .collect::<Vec<_>>();
        assert_eq!(chapter_ids.len(), treatment.selected_beat_ids.len());
        for beat_id in &treatment.selected_beat_ids {
            assert_eq!(chapter_ids.iter().filter(|id| *id == beat_id).count(), 1);
        }
        for chapter in &treatment.chapters {
            assert!(!chapter.beat_ids.is_empty());
            assert!(chapter.summary.contains("Covers:"));
        }

        let markdown = treatment_markdown(&treatment);
        assert!(markdown.contains("Story treatment"));
        assert!(markdown.contains("ch1"));
    }

    #[test]
    fn manga_script_is_deterministic_grounded_and_unique() {
        let canon = table_canon();
        let treatment = build_treatment(&canon, 16);
        let script = build_manga_script(&canon, &treatment);
        let again = build_manga_script(&canon, &treatment);
        assert_eq!(script, again);

        let beat_map = canon
            .beats
            .iter()
            .map(|beat| (beat.id.as_str(), beat))
            .collect::<HashMap<_, _>>();
        let message_map = canon
            .messages
            .iter()
            .map(|message| (message.message_id, message))
            .collect::<HashMap<_, _>>();
        let mut panel_ids = BTreeSet::new();
        let mut covered_beats = BTreeSet::new();

        for scene in &script.scenes {
            for panel in &scene.panels {
                assert!(panel_ids.insert(panel.panel_id.clone()));
                assert_eq!(panel.scene_id, scene.id);
                assert!(!panel.beat_refs.is_empty());
                for beat_ref in &panel.beat_refs {
                    assert!(beat_map.contains_key(beat_ref.as_str()));
                    assert!(treatment.selected_beat_ids.contains(beat_ref));
                    assert!(covered_beats.insert(beat_ref.clone()));
                }
                assert!(!panel.setting.is_empty());
                assert!(panel.visual_notes.is_some());
                assert!(
                    panel
                        .narration
                        .iter()
                        .filter(|line| line.kind == DialogueKind::Narration)
                        .count()
                        >= 1
                );
                assert!(
                    panel
                        .narration
                        .iter()
                        .filter(|line| line.kind == DialogueKind::Narration)
                        .count()
                        <= 3
                );
                assert!(
                    panel.narration.iter().any(|line| line
                        .evidence_refs
                        .iter()
                        .any(|entry| entry.starts_with("derived:board_state:"))),
                    "panel {} should carry board state",
                    panel.panel_id
                );
                for line in &panel.narration {
                    match line.kind {
                        DialogueKind::Narration => {
                            assert!(line.evidence_refs.iter().all(|entry| !entry.starts_with("private_thought:")));
                            assert!(!line.text.contains("private_thought:"));
                        }
                        DialogueKind::InnerMonologue => {
                            panic!("table cut must not contain inner monologue");
                        }
                        DialogueKind::Quote | DialogueKind::DramatizedDialogue | DialogueKind::Sfx => {}
                    }
                }
                assert!(panel.dialogue.len() <= 2);
                for line in &panel.dialogue {
                    assert_eq!(line.kind, DialogueKind::Quote);
                    let message_ref = line.message_ref.expect("quote needs message_ref");
                    let quoted = message_map
                        .get(&message_ref)
                        .unwrap_or_else(|| panic!("unknown message {message_ref}"));
                    assert_eq!(line.text, quoted.text);
                    assert_eq!(line.speaker_seat, Some(quoted.seat));
                    assert!(
                        line.evidence_refs
                            .iter()
                            .any(|entry| entry == &format!("message:{message_ref}"))
                    );
                }
                for line in &panel.sfx {
                    assert_eq!(line.kind, DialogueKind::Sfx);
                }
                if !panel.sfx.is_empty() {
                    assert!(panel.dramatized.iter().any(|entry| entry == "sfx"));
                }
            }
        }
        assert_eq!(covered_beats.len(), treatment.selected_beat_ids.len());
        for beat_id in &treatment.selected_beat_ids {
            assert!(covered_beats.contains(beat_id));
        }

        let all_quotes = script
            .scenes
            .iter()
            .flat_map(|scene| scene.panels.iter())
            .flat_map(|panel| panel.dialogue.iter())
            .filter_map(|line| line.message_ref)
            .collect::<BTreeSet<_>>();
        assert!(all_quotes.contains(&76));
        assert!(all_quotes.contains(&253));
        assert!(all_quotes.contains(&316));

        let markdown = script_markdown(&script);
        assert!(markdown.contains("Manga script"));
        assert!(markdown.contains("Setting:"));
    }

    #[test]
    fn manga_script_uses_one_final_splash_and_varied_sfx() {
        let canon = table_canon();
        let treatment = build_treatment(&canon, 16);
        let script = build_manga_script(&canon, &treatment);
        let beat_map = canon
            .beats
            .iter()
            .map(|beat| (beat.id.as_str(), beat))
            .collect::<HashMap<_, _>>();
        let panels = script.scenes.iter().flat_map(|scene| scene.panels.iter()).collect::<Vec<_>>();
        assert_eq!(panels.len(), treatment.selected_beat_ids.len());

        let final_beat_id = treatment.selected_beat_ids.last().map(String::as_str);
        let mut low = 0usize;
        let mut normal = 0usize;
        let mut climax = 0usize;
        let mut splash = 0usize;
        for panel in &panels {
            match panel.weight {
                PanelWeight::Low => low += 1,
                PanelWeight::Normal => normal += 1,
                PanelWeight::Climax => climax += 1,
                PanelWeight::Splash => splash += 1,
            }
            let beat = beat_map[panel.beat_refs[0].as_str()];
            if beat.kind == BeatKind::Elimination && Some(beat.id.as_str()) != final_beat_id {
                assert_eq!(
                    panel.weight,
                    PanelWeight::Climax,
                    "elimination {} should be a climax beat",
                    panel.panel_id
                );
            }
        }
        assert_eq!(splash, 1);
        assert_eq!(panels.last().expect("target script has panels").weight, PanelWeight::Splash);
        assert_eq!(low, 1);
        assert!(normal >= 1);
        assert!(climax >= 8);

        let sfx_texts = panels
            .iter()
            .flat_map(|panel| panel.sfx.iter())
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>();
        assert!(sfx_texts.len() >= 15);
        let distinct = sfx_texts.iter().collect::<BTreeSet<_>>();
        assert!(distinct.len() >= 8, "sfx should be varied, got {distinct:?}");
        for text in &sfx_texts {
            assert!(!text.is_empty());
            assert!(!text.chars().any(|character| character.is_ascii_digit()));
            assert_ne!(*text, "WHOOSH");
        }
        for panel in &panels {
            let tagged = panel.dramatized.iter().any(|entry| entry == "sfx");
            assert_eq!(tagged, !panel.sfx.is_empty(), "panel {} sfx tag mismatch", panel.panel_id);
        }
    }

    #[test]
    fn table_cut_script_has_no_private_refs_and_respects_eliminations() {
        let canon = table_canon();
        let treatment = build_treatment(&canon, 16);
        let script = build_manga_script(&canon, &treatment);
        let elimination_seqs = collect_elimination_seqs(&canon);
        assert_eq!(elimination_seqs.get(&0), Some(&1905));
        assert_eq!(elimination_seqs.get(&3), Some(&2730));
        assert_eq!(elimination_seqs.get(&2), Some(&3132));

        let beat_map = canon
            .beats
            .iter()
            .map(|beat| (beat.id.as_str(), beat))
            .collect::<HashMap<_, _>>();
        for scene in &script.scenes {
            for panel in &scene.panels {
                let beat = beat_map.get(panel.beat_refs[0].as_str()).unwrap();
                for line in panel.narration.iter().chain(panel.dialogue.iter()) {
                    for evidence in &line.evidence_refs {
                        assert!(!evidence.starts_with("private_thought:"));
                    }
                    assert!(!line.text.contains("private_thought"));
                }
                for character in &panel.characters {
                    if let Some(eliminated_at) = elimination_seqs.get(&character.seat) {
                        assert!(
                            beat.seq_start <= *eliminated_at,
                            "seat {} acts after elimination in {} (beat seq {})",
                            character.seat,
                            panel.panel_id,
                            beat.seq_start
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn directors_cut_script_turns_private_facts_into_inner_monologue() {
        let canon = directors_canon();
        let treatment = build_treatment(&canon, 16);
        let script = build_manga_script(&canon, &treatment);
        let monologues = script
            .scenes
            .iter()
            .flat_map(|scene| scene.panels.iter())
            .flat_map(|panel| panel.narration.iter())
            .filter(|line| line.kind == DialogueKind::InnerMonologue)
            .collect::<Vec<_>>();
        assert!(!monologues.is_empty());
        assert!(monologues.iter().all(|line| line.speaker_seat.is_some()));
        assert!(
            monologues
                .iter()
                .any(|line| line.evidence_refs.iter().any(|entry| entry.starts_with("private_thought:")))
        );
    }

    #[test]
    fn text_model_fixture_overrides_and_default_delegation() {
        let canon = table_canon();
        let deterministic = DeterministicTextModel;
        let treatment = deterministic.treatment(&canon, 16);
        assert_eq!(treatment, build_treatment(&canon, 16));
        assert_eq!(
            deterministic.script(&canon, &treatment),
            build_manga_script(&canon, &treatment)
        );

        let mut overridden_treatment = treatment.clone();
        overridden_treatment.title = "Fixture title".to_owned();
        let treatment_model = FixtureTextModel {
            treatment_override: Some(overridden_treatment.clone()),
            script_override: None,
        };
        assert_eq!(treatment_model.treatment(&canon, 4), overridden_treatment);
        assert_eq!(
            treatment_model.script(&canon, &overridden_treatment),
            build_manga_script(&canon, &overridden_treatment)
        );

        let mut overridden_script = deterministic.script(&canon, &treatment);
        overridden_script.title = "Fixture script".to_owned();
        let script_model = FixtureTextModel {
            treatment_override: None,
            script_override: Some(overridden_script.clone()),
        };
        assert_eq!(script_model.treatment(&canon, 16), treatment);
        assert_eq!(script_model.script(&canon, &treatment), overridden_script);
    }
}
