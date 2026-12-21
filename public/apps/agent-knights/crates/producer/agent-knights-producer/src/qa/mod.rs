use std::collections::{BTreeMap, HashMap, HashSet};

use agent_knights_artifacts::{
    Beat, BeatKind, CanonLedger, CutMode, DialogueKind, DialogueLine, FactClass, MangaPanel, MangaScene, MangaScript,
    PanelPrompts, QaCheck, QaReport, QuoteMessage, StoryTreatment, Storyboard, StoryboardFrame, VisibilityChannel,
};

const FRAME_EPSILON: f32 = 1e-6;
const MIN_LETTERING_TEXT_LEN: usize = 8;

pub struct QaInputs<'a> {
    pub canon: &'a CanonLedger,
    pub treatment: &'a StoryTreatment,
    pub script: &'a MangaScript,
    pub storyboard: Option<&'a Storyboard>,
    pub prompts: Option<&'a PanelPrompts>,
}

pub fn run_qa(inputs: &QaInputs<'_>) -> QaReport {
    let mut checks = Vec::new();
    checks.extend(canon_checks(inputs.canon));
    checks.extend(treatment_checks(inputs.canon, inputs.treatment));
    checks.extend(script_checks(inputs.canon, inputs.treatment, inputs.script));
    if let Some(storyboard) = inputs.storyboard {
        checks.extend(storyboard_checks(inputs.script, storyboard));
    }
    if let Some(prompts) = inputs.prompts {
        checks.extend(prompt_checks(inputs.script, prompts));
    }

    QaReport::from_checks(inputs.script.game_id.clone(), checks)
}

fn check(id: &str, passed: bool, message: impl Into<String>) -> QaCheck {
    QaCheck {
        id: id.to_owned(),
        passed,
        message: message.into(),
    }
}

fn outcome(id: &str, violations: Vec<String>, ok_message: &str) -> QaCheck {
    if violations.is_empty() {
        check(id, true, ok_message)
    } else {
        check(id, false, violations.join("; "))
    }
}

fn schema_check(id: &str, schema: &str, prefix: &str) -> QaCheck {
    if schema.starts_with(prefix) {
        check(id, true, format!("schema {schema}"))
    } else {
        check(id, false, format!("schema {schema:?} does not start with {prefix:?}"))
    }
}

fn normalize_whitespace(text: &str) -> String { text.split_whitespace().collect::<Vec<_>>().join(" ") }

fn beat_map(canon: &CanonLedger) -> HashMap<&str, &Beat> {
    let mut beats = HashMap::new();
    for beat in &canon.beats {
        beats.entry(beat.id.as_str()).or_insert(beat);
    }
    beats
}

fn message_map(canon: &CanonLedger) -> HashMap<u64, &QuoteMessage> {
    let mut messages = HashMap::new();
    for message in &canon.messages {
        messages.entry(message.message_id).or_insert(message);
    }
    messages
}

fn panel_entries(script: &MangaScript) -> Vec<(&MangaScene, &MangaPanel)> {
    script
        .scenes
        .iter()
        .flat_map(|scene| scene.panels.iter().map(move |panel| (scene, panel)))
        .collect()
}

fn panel_lines(panel: &MangaPanel) -> impl Iterator<Item = &DialogueLine> {
    panel.narration.iter().chain(panel.dialogue.iter()).chain(panel.sfx.iter())
}

fn beat_kind_is_opening(kind: BeatKind) -> bool {
    match kind {
        BeatKind::Opening => true,
        BeatKind::Spell
        | BeatKind::Combat
        | BeatKind::Elimination
        | BeatKind::Talk
        | BeatKind::Setup
        | BeatKind::Background
        | BeatKind::Other => false,
    }
}

fn beat_kind_is_elimination(kind: BeatKind) -> bool {
    match kind {
        BeatKind::Opening => false,
        BeatKind::Spell | BeatKind::Combat => false,
        BeatKind::Elimination => true,
        BeatKind::Talk | BeatKind::Setup | BeatKind::Background | BeatKind::Other => false,
    }
}

fn fact_requires_evidence(class: FactClass) -> bool {
    match class {
        FactClass::Observed | FactClass::Derived => true,
        FactClass::Reported | FactClass::Editorial | FactClass::Unknown => false,
    }
}

fn dialogue_kind_is_inner_monologue(kind: DialogueKind) -> bool {
    match kind {
        DialogueKind::Quote | DialogueKind::DramatizedDialogue | DialogueKind::Narration => false,
        DialogueKind::InnerMonologue => true,
        DialogueKind::Sfx => false,
    }
}

fn dialogue_kind_label(kind: DialogueKind) -> &'static str {
    match kind {
        DialogueKind::Quote => "quote",
        DialogueKind::DramatizedDialogue => "dramatized dialogue",
        DialogueKind::Narration => "narration",
        DialogueKind::InnerMonologue => "inner monologue",
        DialogueKind::Sfx => "sfx",
    }
}

fn canon_checks(canon: &CanonLedger) -> Vec<QaCheck> {
    let mut checks = vec![schema_check("canon.schema", &canon.schema, "ak.canon.v")];

    let mut seen_beats = HashSet::new();
    let mut beat_id_violations = Vec::new();
    for beat in &canon.beats {
        if !seen_beats.insert(beat.id.as_str()) {
            beat_id_violations.push(format!("duplicate beat id {}", beat.id));
        }
    }
    checks.push(outcome("canon.beat_ids_unique", beat_id_violations, "beat ids are unique"));

    let mut evidence_violations = Vec::new();
    for beat in &canon.beats {
        for fact in &beat.facts {
            if fact_requires_evidence(fact.class)
                && (fact.evidence.is_empty() || fact.evidence.iter().any(|entry| entry.trim().is_empty()))
            {
                evidence_violations.push(format!("fact {} in beat {} lacks evidence", fact.id, beat.id));
            }
        }
    }
    checks.push(outcome(
        "canon.fact_evidence",
        evidence_violations,
        "observed and derived facts carry evidence",
    ));

    let privacy_violations = match canon.cut {
        CutMode::Table => {
            let mut violations = Vec::new();
            for beat in &canon.beats {
                for fact in &beat.facts {
                    if fact.channel == Some(VisibilityChannel::PrivateCommentary) {
                        violations.push(format!(
                            "fact {} in beat {} is private commentary in table cut",
                            fact.id, beat.id
                        ));
                    }
                    for evidence in &fact.evidence {
                        if evidence.starts_with("private_thought:") || evidence.starts_with("private_hidden_draw:") {
                            violations.push(format!(
                                "fact {} in beat {} cites private evidence {} in table cut",
                                fact.id, beat.id, evidence
                            ));
                        }
                    }
                }
            }
            violations
        }
        CutMode::DirectorsCut => Vec::new(),
    };
    checks.push(outcome(
        "canon.table_cut_privacy",
        privacy_violations,
        "table cut excludes private facts and evidence",
    ));

    let mut chronology_violations = Vec::new();
    let mut last_seq_start: Option<u64> = None;
    for beat in &canon.beats {
        if beat_kind_is_opening(beat.kind) {
            continue;
        }
        if let Some(previous) = last_seq_start
            && beat.seq_start < previous
        {
            chronology_violations.push(format!(
                "beat {} starts at seq {} before previous seq {}",
                beat.id, beat.seq_start, previous
            ));
        }
        last_seq_start = Some(beat.seq_start);
    }
    checks.push(outcome(
        "canon.beats_chronological",
        chronology_violations,
        "non-opening beats are ordered by seq_start",
    ));

    checks
}

fn treatment_checks(canon: &CanonLedger, treatment: &StoryTreatment) -> Vec<QaCheck> {
    let canon_beats = beat_map(canon);
    let mut checks = vec![schema_check("treatment.schema", &treatment.schema, "ak.treatment.v")];

    checks.push(check(
        "treatment.selected_beat_ids_nonempty",
        !treatment.selected_beat_ids.is_empty(),
        if treatment.selected_beat_ids.is_empty() {
            "treatment selects no beats".to_owned()
        } else {
            format!("treatment selects {} beats", treatment.selected_beat_ids.len())
        },
    ));

    let mut seen_selected = HashSet::new();
    let mut unique_violations = Vec::new();
    for beat_id in &treatment.selected_beat_ids {
        if !seen_selected.insert(beat_id.as_str()) {
            unique_violations.push(format!("duplicate selected beat id {beat_id}"));
        }
    }
    checks.push(outcome(
        "treatment.selected_beat_ids_unique",
        unique_violations,
        "selected beat ids are unique",
    ));

    let mut known_violations = Vec::new();
    for beat_id in &treatment.selected_beat_ids {
        if !canon_beats.contains_key(beat_id.as_str()) {
            known_violations.push(format!("selected beat {beat_id} does not exist in canon"));
        }
    }
    checks.push(outcome(
        "treatment.selected_beat_ids_known",
        known_violations,
        "selected beats exist in canon",
    ));

    let mut chronology_violations = Vec::new();
    let mut previous_key: Option<(u8, u64)> = None;
    for beat_id in &treatment.selected_beat_ids {
        let Some(beat) = canon_beats.get(beat_id.as_str()) else {
            continue;
        };
        let key = match beat_kind_is_opening(beat.kind) {
            true => (0u8, beat.seq_start),
            false => (1u8, beat.seq_start),
        };
        if let Some(previous) = previous_key
            && key < previous
        {
            chronology_violations.push(format!(
                "selected beat {beat_id} at seq {} is out of chronological order",
                beat.seq_start
            ));
        }
        previous_key = Some(key);
    }
    checks.push(outcome(
        "treatment.selected_beats_chronological",
        chronology_violations,
        "selected beats are chronological with opening first",
    ));

    checks.push(check(
        "treatment.chapters_nonempty",
        !treatment.chapters.is_empty(),
        if treatment.chapters.is_empty() {
            "treatment has no chapters".to_owned()
        } else {
            format!("treatment has {} chapters", treatment.chapters.len())
        },
    ));

    let mut seen_chapters = HashSet::new();
    let mut chapter_id_violations = Vec::new();
    for chapter in &treatment.chapters {
        if !seen_chapters.insert(chapter.id.as_str()) {
            chapter_id_violations.push(format!("duplicate chapter id {}", chapter.id));
        }
    }
    checks.push(outcome(
        "treatment.chapter_ids_unique",
        chapter_id_violations,
        "chapter ids are unique",
    ));

    let selected_ids: HashSet<&str> = treatment.selected_beat_ids.iter().map(String::as_str).collect();
    let mut chapter_owner: HashMap<&str, &str> = HashMap::new();
    let mut partition_violations = Vec::new();
    for chapter in &treatment.chapters {
        for beat_id in &chapter.beat_ids {
            if !selected_ids.contains(beat_id.as_str()) {
                partition_violations.push(format!("chapter {} includes unselected beat {beat_id}", chapter.id));
            }
            if let Some(first_chapter) = chapter_owner.get(beat_id.as_str()) {
                partition_violations.push(format!(
                    "beat {beat_id} is assigned to multiple chapters: {first_chapter} and {}",
                    chapter.id
                ));
            } else {
                chapter_owner.insert(beat_id.as_str(), chapter.id.as_str());
            }
        }
    }
    for beat_id in &treatment.selected_beat_ids {
        if !chapter_owner.contains_key(beat_id.as_str()) {
            partition_violations.push(format!("selected beat {beat_id} is not assigned to any chapter"));
        }
    }
    checks.push(outcome(
        "treatment.chapter_beats_partition_selected",
        partition_violations,
        "chapters partition the selected beats",
    ));

    checks
}

fn script_checks(canon: &CanonLedger, treatment: &StoryTreatment, script: &MangaScript) -> Vec<QaCheck> {
    let canon_beats = beat_map(canon);
    let messages = message_map(canon);
    let selected: HashSet<&str> = treatment.selected_beat_ids.iter().map(String::as_str).collect();
    let panels = panel_entries(script);

    let mut checks = vec![schema_check("script.schema", &script.schema, "ak.script.v")];

    let mut seen_scenes = HashSet::new();
    let mut scene_violations = Vec::new();
    for scene in &script.scenes {
        if !seen_scenes.insert(scene.id.as_str()) {
            scene_violations.push(format!("duplicate scene id {}", scene.id));
        }
    }
    checks.push(outcome("script.scene_ids_unique", scene_violations, "scene ids are unique"));

    let mut seen_panels = HashSet::new();
    let mut panel_violations = Vec::new();
    for (_, panel) in &panels {
        if !seen_panels.insert(panel.panel_id.as_str()) {
            panel_violations.push(format!("duplicate panel id {}", panel.panel_id));
        }
    }
    checks.push(outcome("script.panel_ids_unique", panel_violations, "panel ids are unique"));

    let mut scene_match_violations = Vec::new();
    for (scene, panel) in &panels {
        if panel.scene_id != scene.id {
            scene_match_violations.push(format!(
                "panel {} declares scene {} but lives in scene {}",
                panel.panel_id, panel.scene_id, scene.id
            ));
        }
    }
    checks.push(outcome(
        "script.panel_scene_matches",
        scene_match_violations,
        "panel scene ids match owning scenes",
    ));

    let mut scene_beat_violations = Vec::new();
    for scene in &script.scenes {
        for beat_id in &scene.beat_ids {
            if !canon_beats.contains_key(beat_id.as_str()) {
                scene_beat_violations.push(format!("scene {} references unknown beat {beat_id}", scene.id));
            }
        }
    }
    checks.push(outcome(
        "script.scene_beats_exist",
        scene_beat_violations,
        "scene beats exist in canon",
    ));

    let mut panel_beat_violations = Vec::new();
    for (_, panel) in &panels {
        if panel.beat_refs.is_empty() {
            panel_beat_violations.push(format!("panel {} has no beat refs", panel.panel_id));
        }
        for beat_id in &panel.beat_refs {
            if !selected.contains(beat_id.as_str()) {
                panel_beat_violations.push(format!("panel {} references unselected beat {beat_id}", panel.panel_id));
            }
        }
    }
    checks.push(outcome(
        "script.panel_beat_refs",
        panel_beat_violations,
        "every panel references selected treatment beats",
    ));

    let mut covered = HashSet::new();
    for (_, panel) in &panels {
        for beat_id in &panel.beat_refs {
            covered.insert(beat_id.as_str());
        }
    }
    let mut coverage_violations = Vec::new();
    for beat_id in &treatment.selected_beat_ids {
        if !covered.contains(beat_id.as_str()) {
            coverage_violations.push(format!("selected beat {beat_id} is not covered by any panel"));
        }
    }
    checks.push(outcome(
        "script.selected_beats_covered",
        coverage_violations,
        "every selected beat is covered by a panel",
    ));

    let mut quote_violations = Vec::new();
    let mut non_quote_violations = Vec::new();
    let mut quote_evidence_violations = Vec::new();
    for (_, panel) in &panels {
        for line in panel_lines(panel) {
            match line.kind {
                DialogueKind::Quote => {
                    let Some(message_ref) = line.message_ref else {
                        quote_violations.push(format!(
                            "quote line {} in panel {} has no message_ref",
                            line.id, panel.panel_id
                        ));
                        continue;
                    };
                    let Some(message) = messages.get(&message_ref) else {
                        quote_violations.push(format!(
                            "quote line {} in panel {} references unknown message {message_ref}",
                            line.id, panel.panel_id
                        ));
                        continue;
                    };
                    if normalize_whitespace(&line.text) != normalize_whitespace(&message.text) {
                        quote_violations.push(format!(
                            "quote line {} in panel {} does not match message {message_ref}",
                            line.id, panel.panel_id
                        ));
                    }
                    if line.speaker_seat != Some(message.seat) {
                        quote_violations.push(format!(
                            "quote line {} in panel {} has speaker {:?} but message {message_ref} belongs to seat {}",
                            line.id, panel.panel_id, line.speaker_seat, message.seat
                        ));
                    }
                    let expected_evidence = format!("message:{message_ref}");
                    if !line.evidence_refs.iter().any(|reference| reference == &expected_evidence) {
                        quote_evidence_violations.push(format!(
                            "quote line {} in panel {} lacks evidence {}",
                            line.id, panel.panel_id, expected_evidence
                        ));
                    }
                }
                DialogueKind::DramatizedDialogue | DialogueKind::Narration | DialogueKind::InnerMonologue | DialogueKind::Sfx => {
                    if let Some(message_ref) = line.message_ref {
                        non_quote_violations.push(format!(
                            "{} line {} in panel {} must not carry message_ref {}",
                            dialogue_kind_label(line.kind),
                            line.id,
                            panel.panel_id,
                            message_ref
                        ));
                    }
                }
            }
        }
    }
    checks.push(outcome(
        "script.quotes_match_messages",
        quote_violations,
        "quotes match canon messages and speakers",
    ));
    checks.push(outcome(
        "script.non_quote_message_refs",
        non_quote_violations,
        "non-quote lines carry no message_ref",
    ));
    checks.push(outcome(
        "script.quote_evidence_refs",
        quote_evidence_violations,
        "quotes cite their message evidence",
    ));

    let table_privacy_violations = match canon.cut {
        CutMode::Table => {
            let mut violations = Vec::new();
            for (_, panel) in &panels {
                for line in panel_lines(panel) {
                    if dialogue_kind_is_inner_monologue(line.kind) {
                        violations.push(format!(
                            "panel {} line {} uses inner monologue in table cut",
                            panel.panel_id, line.id
                        ));
                    }
                    for reference in &line.evidence_refs {
                        if reference.starts_with("private_thought:") || reference.starts_with("private_hidden_draw:") {
                            violations.push(format!(
                                "panel {} line {} cites private evidence {} in table cut",
                                panel.panel_id, line.id, reference
                            ));
                        }
                    }
                }
            }
            violations
        }
        CutMode::DirectorsCut => Vec::new(),
    };
    checks.push(outcome(
        "script.table_cut_privacy",
        table_privacy_violations,
        "table cut script excludes private lines and evidence",
    ));

    let mut known_cards = Vec::new();
    for beat in &canon.beats {
        for card in &beat.cards {
            if !card.trim().is_empty() {
                known_cards.push(card.clone());
            }
        }
    }
    for seat in &canon.seats {
        if !seat.commander.trim().is_empty() {
            known_cards.push(seat.commander.clone());
        }
    }
    known_cards.sort();
    known_cards.dedup();

    let all_commanders: HashSet<String> = canon
        .seats
        .iter()
        .filter(|seat| !seat.commander.trim().is_empty())
        .map(|seat| seat.commander.to_lowercase())
        .collect();

    let mut card_violations = Vec::new();
    for (_, panel) in &panels {
        let mut allowed: HashSet<String> = all_commanders.clone();
        for beat_id in &panel.beat_refs {
            if let Some(beat) = canon_beats.get(beat_id.as_str()) {
                for card in &beat.cards {
                    allowed.insert(card.to_lowercase());
                }
            }
        }

        let mut mentioned = Vec::new();
        for line in panel.narration.iter().chain(panel.dialogue.iter()) {
            // Board snapshots are derived from the event stream, not beat card lists.
            if line
                .evidence_refs
                .iter()
                .any(|reference| reference.starts_with("derived:board_state:"))
            {
                continue;
            }
            let text = line.text.to_lowercase();
            for card in &known_cards {
                let card_lower = card.to_lowercase();
                if text.contains(&card_lower) && !allowed.contains(&card_lower) && !mentioned.contains(card) {
                    mentioned.push(card.clone());
                }
            }
        }
        for card in mentioned {
            card_violations.push(format!("panel {} mentions ungrounded card {card:?}", panel.panel_id));
        }
    }
    checks.push(outcome(
        "script.card_names_grounded",
        card_violations,
        "mentioned cards are grounded in panel beats or commanders",
    ));

    let mut number_violations = Vec::new();
    for (_, panel) in &panels {
        let mut allowed_numbers: HashSet<String> = HashSet::new();

        for beat_id in &panel.beat_refs {
            let Some(beat) = canon_beats.get(beat_id.as_str()) else {
                continue;
            };
            for number in digit_groups(&beat.title) {
                allowed_numbers.insert(number);
            }
            for number in digit_groups(&beat.summary) {
                allowed_numbers.insert(number);
            }
            for fact in &beat.facts {
                for number in digit_groups(&fact.statement) {
                    allowed_numbers.insert(number);
                }
            }
            for message_id in &beat.message_ids {
                if let Some(message) = messages.get(message_id) {
                    for number in digit_groups(&message.text) {
                        allowed_numbers.insert(number);
                    }
                }
            }
        }
        for line in panel_lines(panel) {
            if let Some(message_ref) = line.message_ref
                && let Some(message) = messages.get(&message_ref)
            {
                for number in digit_groups(&message.text) {
                    allowed_numbers.insert(number);
                }
            }
        }

        for line in panel.narration.iter().chain(panel.dialogue.iter()) {
            for number in digit_groups(&line.text) {
                if !allowed_numbers.contains(&number) {
                    number_violations.push(format!(
                        "panel {} line {} cites unsupported number {number}",
                        panel.panel_id, line.id
                    ));
                }
            }
        }
    }
    checks.push(outcome(
        "script.numbers_grounded",
        number_violations,
        "all narration and dialogue numbers are grounded in canon",
    ));

    let eliminated = eliminated_seats(canon);
    let mut character_elim_violations = Vec::new();
    let mut dialogue_elim_violations = Vec::new();
    for (_, panel) in &panels {
        let panel_seq_start = panel
            .beat_refs
            .iter()
            .filter_map(|beat_id| canon_beats.get(beat_id.as_str()).map(|beat| beat.seq_start))
            .min();
        let Some(panel_seq_start) = panel_seq_start else {
            continue;
        };

        for character in &panel.characters {
            if let Some(&eliminated_at) = eliminated.get(&character.seat)
                && panel_seq_start > eliminated_at
            {
                character_elim_violations.push(format!(
                    "panel {} features seat {} after elimination at seq {}",
                    panel.panel_id, character.seat, eliminated_at
                ));
            }
        }

        for line in panel.narration.iter().chain(panel.dialogue.iter()) {
            let Some(speaker) = line.speaker_seat else {
                continue;
            };
            let Some(&eliminated_at) = eliminated.get(&speaker) else {
                continue;
            };
            if panel_seq_start <= eliminated_at {
                continue;
            }
            match line.kind {
                DialogueKind::Quote => {}
                DialogueKind::DramatizedDialogue => {
                    dialogue_elim_violations.push(format!(
                        "panel {} line {} is dramatized dialogue by eliminated seat {} after seq {}",
                        panel.panel_id, line.id, speaker, eliminated_at
                    ));
                }
                DialogueKind::Narration => {}
                DialogueKind::InnerMonologue => {
                    dialogue_elim_violations.push(format!(
                        "panel {} line {} is inner monologue by eliminated seat {} after seq {}",
                        panel.panel_id, line.id, speaker, eliminated_at
                    ));
                }
                DialogueKind::Sfx => {}
            }
        }
    }
    checks.push(outcome(
        "script.post_elimination_characters",
        character_elim_violations,
        "eliminated seats do not appear in later panels",
    ));
    checks.push(outcome(
        "script.post_elimination_dialogue",
        dialogue_elim_violations,
        "eliminated seats have no post-elimination dramatized dialogue",
    ));

    checks
}

fn eliminated_seats(canon: &CanonLedger) -> BTreeMap<usize, u64> {
    let mut eliminated: BTreeMap<usize, u64> = BTreeMap::new();
    for beat in &canon.beats {
        if !beat_kind_is_elimination(beat.kind) {
            continue;
        }
        let Some(seat) = elimination_seat(beat, canon) else {
            continue;
        };
        eliminated
            .entry(seat)
            .and_modify(|seq_end: &mut u64| *seq_end = (*seq_end).min(beat.seq_end))
            .or_insert(beat.seq_end);
    }
    eliminated
}

fn elimination_seat(beat: &Beat, canon: &CanonLedger) -> Option<usize> {
    if let Some(seat) = beat.actors.first() {
        return Some(*seat);
    }

    for fact in &beat.facts {
        if let Some(seat) = seat_number_in_text(&fact.statement) {
            return Some(seat);
        }
    }
    for fact in &beat.facts {
        let statement = fact.statement.to_lowercase();
        for seat in &canon.seats {
            let name = seat.player_name.trim().to_lowercase();
            if !name.is_empty() && statement.contains(&name) {
                return Some(seat.seat);
            }
        }
    }

    let fallback_text = format!("{} {}", beat.title, beat.summary);
    if let Some(seat) = seat_number_in_text(&fallback_text) {
        return Some(seat);
    }
    let fallback_lower = fallback_text.to_lowercase();
    for seat in &canon.seats {
        let name = seat.player_name.trim().to_lowercase();
        if !name.is_empty() && fallback_lower.contains(&name) {
            return Some(seat.seat);
        }
    }

    None
}

fn seat_number_in_text(text: &str) -> Option<usize> {
    let lower = text.to_lowercase();
    let bytes = lower.as_bytes();
    let mut search_from = 0;
    while let Some(offset) = lower[search_from..].find("seat") {
        let mut pos = search_from + offset + 4;
        while pos < bytes.len() && (bytes[pos] == b' ' || bytes[pos] == b':' || bytes[pos] == b'#') {
            pos += 1;
        }
        let start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        if pos > start
            && let Ok(seat) = lower[start..pos].parse::<usize>()
        {
            return Some(seat);
        }
        search_from += offset + 4;
    }
    None
}

fn digit_groups(text: &str) -> Vec<String> {
    let mut groups = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        if character.is_ascii_digit() {
            current.push(character);
        } else if !current.is_empty() {
            groups.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups
}

fn storyboard_checks(script: &MangaScript, storyboard: &Storyboard) -> Vec<QaCheck> {
    let script_panel_ids: Vec<&str> = script
        .scenes
        .iter()
        .flat_map(|scene| scene.panels.iter().map(|panel| panel.panel_id.as_str()))
        .collect();
    let script_panel_set: HashSet<&str> = script_panel_ids.iter().copied().collect();

    let mut checks = vec![
        schema_check("storyboard.schema", &storyboard.schema, "ak.storyboard.v"),
        check(
            "storyboard.pages_nonempty",
            !storyboard.pages.is_empty(),
            if storyboard.pages.is_empty() {
                "storyboard has no pages".to_owned()
            } else {
                format!("storyboard has {} pages", storyboard.pages.len())
            },
        ),
    ];

    let mut page_number_violations = Vec::new();
    for (index, page) in storyboard.pages.iter().enumerate() {
        let expected = index as u32 + 1;
        if page.page_number != expected {
            page_number_violations.push(format!(
                "page at index {index} is numbered {} instead of {expected}",
                page.page_number
            ));
        }
    }
    checks.push(outcome(
        "storyboard.page_numbers",
        page_number_violations,
        "page numbers are sequential from 1",
    ));

    let mut placement_counts: HashMap<&str, usize> = HashMap::new();
    let mut unknown_violations = Vec::new();
    for page in &storyboard.pages {
        for frame in &page.frames {
            if !script_panel_set.contains(frame.panel_id.as_str()) {
                unknown_violations.push(format!(
                    "page {} references unknown panel {}",
                    page.page_number, frame.panel_id
                ));
            }
            *placement_counts.entry(frame.panel_id.as_str()).or_insert(0) += 1;
        }
    }
    let mut coverage_violations = Vec::new();
    for panel_id in &script_panel_ids {
        let count = placement_counts.get(panel_id).copied().unwrap_or(0);
        if count != 1 {
            coverage_violations.push(format!("panel {panel_id} appears {count} times in storyboard"));
        }
    }
    checks.push(outcome(
        "storyboard.panel_coverage",
        coverage_violations,
        "every script panel is placed exactly once",
    ));
    checks.push(outcome(
        "storyboard.unknown_panels",
        unknown_violations,
        "storyboard only places script panels",
    ));

    let mut bounds_violations = Vec::new();
    let mut overlap_violations = Vec::new();
    let mut reading_order_violations = Vec::new();
    for page in &storyboard.pages {
        for frame in &page.frames {
            let valid = frame.x.is_finite()
                && frame.y.is_finite()
                && frame.width.is_finite()
                && frame.height.is_finite()
                && frame.x >= 0.0
                && frame.y >= 0.0
                && frame.width > 0.0
                && frame.height > 0.0
                && frame.x + frame.width <= 1.0 + FRAME_EPSILON
                && frame.y + frame.height <= 1.0 + FRAME_EPSILON;
            if !valid {
                bounds_violations.push(format!(
                    "page {} frame {} is outside unit bounds ({}, {}, {}x{})",
                    page.page_number, frame.panel_id, frame.x, frame.y, frame.width, frame.height
                ));
            }
        }

        for (index, first) in page.frames.iter().enumerate() {
            for second in page.frames.iter().skip(index + 1) {
                if rects_overlap(first, second) {
                    overlap_violations.push(format!(
                        "page {} frames {} and {} overlap",
                        page.page_number, first.panel_id, second.panel_id
                    ));
                }
            }
        }

        let mut seen_orders = HashSet::new();
        for frame in &page.frames {
            if frame.reading_order == 0 || !seen_orders.insert(frame.reading_order) {
                reading_order_violations.push(format!(
                    "page {} has invalid or duplicate reading_order {} for panel {}",
                    page.page_number, frame.reading_order, frame.panel_id
                ));
            }
        }
    }
    checks.push(outcome(
        "storyboard.frame_bounds",
        bounds_violations,
        "all frames fit within unit bounds",
    ));
    checks.push(outcome(
        "storyboard.no_overlap",
        overlap_violations,
        "frames do not overlap within a page",
    ));
    checks.push(outcome(
        "storyboard.reading_order",
        reading_order_violations,
        "reading order is unique and positive per page",
    ));

    checks
}

fn rects_overlap(a: &StoryboardFrame, b: &StoryboardFrame) -> bool {
    a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y
}

fn prompt_checks(script: &MangaScript, prompts: &PanelPrompts) -> Vec<QaCheck> {
    let script_panel_ids: Vec<&str> = script
        .scenes
        .iter()
        .flat_map(|scene| scene.panels.iter().map(|panel| panel.panel_id.as_str()))
        .collect();
    let script_panel_set: HashSet<&str> = script_panel_ids.iter().copied().collect();

    let mut checks = vec![schema_check("prompts.schema", &prompts.schema, "ak.panel_prompts.v")];

    let mut counts: HashMap<&str, usize> = HashMap::new();
    let mut coverage_violations = Vec::new();
    for prompt in &prompts.panels {
        if !script_panel_set.contains(prompt.panel_id.as_str()) {
            coverage_violations.push(format!("prompt for unknown panel {}", prompt.panel_id));
        }
        *counts.entry(prompt.panel_id.as_str()).or_insert(0) += 1;
    }
    for panel_id in &script_panel_ids {
        let count = counts.get(panel_id).copied().unwrap_or(0);
        if count != 1 {
            coverage_violations.push(format!("panel {panel_id} has {count} prompts"));
        }
    }
    checks.push(outcome(
        "prompts.panel_coverage",
        coverage_violations,
        "one prompt per script panel",
    ));

    let dialogue_texts = collect_dialogue_texts(script);
    let mut field_violations = Vec::new();
    let mut hash_violations = Vec::new();
    let mut negative_violations = Vec::new();
    let mut dialogue_violations = Vec::new();
    for prompt in &prompts.panels {
        if prompt.positive.trim().is_empty() || prompt.negative.trim().is_empty() || prompt.prompt_hash.trim().is_empty() {
            field_violations.push(format!(
                "prompt {} has an empty positive, negative, or hash field",
                prompt.panel_id
            ));
        }
        if !is_sha256_hex(&prompt.prompt_hash) {
            hash_violations.push(format!(
                "prompt {} hash is not a 64-character hex digest: {:?}",
                prompt.panel_id, prompt.prompt_hash
            ));
        }
        let negative_lower = prompt.negative.to_lowercase();
        if !negative_lower.contains("text") && !negative_lower.contains("lettering") {
            negative_violations.push(format!(
                "prompt {} negative does not forbid text or lettering",
                prompt.panel_id
            ));
        }

        let positive_normalized = normalize_whitespace(&prompt.positive);
        for (source_panel, line_id, text) in &dialogue_texts {
            if positive_normalized.contains(text.as_str()) {
                dialogue_violations.push(format!(
                    "prompt {} positive contains dialogue line {line_id} from panel {source_panel}",
                    prompt.panel_id
                ));
            }
        }
    }
    checks.push(outcome(
        "prompts.prompt_fields",
        field_violations,
        "prompt fields are non-empty",
    ));
    checks.push(outcome(
        "prompts.prompt_hash_format",
        hash_violations,
        "prompt hashes are sha256 hex digests",
    ));
    checks.push(outcome(
        "prompts.negative_excludes_text",
        negative_violations,
        "negative prompts forbid text and lettering",
    ));
    checks.push(outcome(
        "prompts.no_dialogue_text",
        dialogue_violations,
        "positive prompts contain no dialogue text",
    ));

    checks
}

fn collect_dialogue_texts(script: &MangaScript) -> Vec<(String, String, String)> {
    let mut texts = Vec::new();
    for scene in &script.scenes {
        for panel in &scene.panels {
            for line in panel_lines(panel) {
                let normalized = normalize_whitespace(&line.text);
                if normalized.chars().count() >= MIN_LETTERING_TEXT_LEN {
                    texts.push((panel.panel_id.clone(), line.id.clone(), normalized));
                }
            }
        }
    }
    texts
}

fn is_sha256_hex(value: &str) -> bool { value.len() == 64 && value.chars().all(|character| character.is_ascii_hexdigit()) }

#[cfg(test)]
mod tests {
    use agent_knights_artifacts::{
        CanonStats, CardDepiction, Fact, LifeTotal, PanelCharacter, PanelWeight, SeatInfo, SourceCapabilities, StoryboardPage,
        TreatmentChapter,
    };

    use super::*;

    const QUOTE_TEXT: &str = "Kaalia, meet the fireplace. Everybody's invited - cats, angels, the whole block.";

    struct Fixture {
        canon: CanonLedger,
        treatment: StoryTreatment,
        script: MangaScript,
        storyboard: Storyboard,
        prompts: PanelPrompts,
    }

    fn dialogue_line(
        id: &str,
        kind: DialogueKind,
        text: &str,
        speaker: Option<usize>,
        message_ref: Option<u64>,
        evidence: &[&str],
    ) -> DialogueLine {
        DialogueLine {
            id: id.to_owned(),
            speaker_seat: speaker,
            kind,
            text: text.to_owned(),
            message_ref,
            beat_refs: Vec::new(),
            evidence_refs: evidence.iter().map(|entry| (*entry).to_owned()).collect(),
        }
    }

    fn canon_fixture() -> CanonLedger {
        CanonLedger {
            schema: "ak.canon.v1".to_owned(),
            game_id: "game-1".to_owned(),
            cut: CutMode::Table,
            source: "fixture".to_owned(),
            title: "QA Test".to_owned(),
            winner: Some(0),
            final_lives: vec![LifeTotal { seat: 0, life: 20 }, LifeTotal { seat: 1, life: 0 }],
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
                    personality: Some("scheming".to_owned()),
                },
            ],
            capabilities: SourceCapabilities::default(),
            stats: CanonStats::default(),
            beats: vec![
                Beat {
                    id: "b-opening".to_owned(),
                    kind: BeatKind::Opening,
                    title: "Opening table talk".to_owned(),
                    summary: "The table settles in.".to_owned(),
                    round: 0,
                    turn: 0,
                    phase: None,
                    seq_start: 0,
                    seq_end: 10,
                    actors: vec![0, 1],
                    cards: Vec::new(),
                    facts: vec![Fact {
                        id: "f-open".to_owned(),
                        class: FactClass::Observed,
                        statement: "The game begins with Warlord and Broker at the table.".to_owned(),
                        evidence: vec!["event:1".to_owned()],
                        channel: None,
                    }],
                    message_ids: Vec::new(),
                    visibility: VisibilityChannel::Public,
                    significance: 40,
                },
                Beat {
                    id: "b-cast".to_owned(),
                    kind: BeatKind::Spell,
                    title: "Blasphemous Act".to_owned(),
                    summary: "Warlord casts Blasphemous Act in round 4.".to_owned(),
                    round: 4,
                    turn: 4,
                    phase: Some("first main phase".to_owned()),
                    seq_start: 100,
                    seq_end: 120,
                    actors: vec![0],
                    cards: vec!["Blasphemous Act".to_owned()],
                    facts: vec![
                        Fact {
                            id: "f-cast".to_owned(),
                            class: FactClass::Observed,
                            statement: "Warlord casts Blasphemous Act in round 4, turn 4.".to_owned(),
                            evidence: vec!["event:101".to_owned()],
                            channel: None,
                        },
                        Fact {
                            id: "f-damage".to_owned(),
                            class: FactClass::Derived,
                            statement: "Blasphemous Act deals 13 damage to each creature.".to_owned(),
                            evidence: vec!["event:110".to_owned()],
                            channel: None,
                        },
                    ],
                    message_ids: vec![76],
                    visibility: VisibilityChannel::Public,
                    significance: 90,
                },
                Beat {
                    id: "b-elim".to_owned(),
                    kind: BeatKind::Elimination,
                    title: "Broker eliminated".to_owned(),
                    summary: "Broker is eliminated after the wipe.".to_owned(),
                    round: 4,
                    turn: 4,
                    phase: None,
                    seq_start: 130,
                    seq_end: 150,
                    actors: vec![1],
                    cards: Vec::new(),
                    facts: vec![Fact {
                        id: "f-elim".to_owned(),
                        class: FactClass::Observed,
                        statement: "Broker loses the game with 0 life.".to_owned(),
                        evidence: vec!["event:140".to_owned()],
                        channel: None,
                    }],
                    message_ids: Vec::new(),
                    visibility: VisibilityChannel::Public,
                    significance: 100,
                },
                Beat {
                    id: "b-aftermath".to_owned(),
                    kind: BeatKind::Talk,
                    title: "Closing words".to_owned(),
                    summary: "Warlord wins the table.".to_owned(),
                    round: 5,
                    turn: 5,
                    phase: None,
                    seq_start: 160,
                    seq_end: 180,
                    actors: vec![0],
                    cards: Vec::new(),
                    facts: vec![Fact {
                        id: "f-win".to_owned(),
                        class: FactClass::Observed,
                        statement: "Warlord wins the game.".to_owned(),
                        evidence: vec!["event:170".to_owned()],
                        channel: None,
                    }],
                    message_ids: Vec::new(),
                    visibility: VisibilityChannel::Public,
                    significance: 70,
                },
            ],
            messages: vec![QuoteMessage {
                message_id: 76,
                seat: 0,
                player_name: "Warlord".to_owned(),
                round: 4,
                turn: 4,
                phase: Some("first main phase".to_owned()),
                timestamp: None,
                text: QUOTE_TEXT.to_owned(),
            }],
        }
    }

    fn treatment_fixture() -> StoryTreatment {
        StoryTreatment {
            schema: "ak.treatment.v1".to_owned(),
            game_id: "game-1".to_owned(),
            title: "QA Test".to_owned(),
            logline: "A table wipe decides everything.".to_owned(),
            page_budget: 4,
            chapters: vec![
                TreatmentChapter {
                    id: "ch1".to_owned(),
                    title: "Opening".to_owned(),
                    summary: "The table settles and the spell lands.".to_owned(),
                    beat_ids: vec!["b-opening".to_owned(), "b-cast".to_owned()],
                },
                TreatmentChapter {
                    id: "ch2".to_owned(),
                    title: "Aftermath".to_owned(),
                    summary: "The loser leaves and the winner stands.".to_owned(),
                    beat_ids: vec!["b-elim".to_owned(), "b-aftermath".to_owned()],
                },
            ],
            selected_beat_ids: vec![
                "b-opening".to_owned(),
                "b-cast".to_owned(),
                "b-elim".to_owned(),
                "b-aftermath".to_owned(),
            ],
        }
    }

    struct PanelExtras<'a> {
        narration: Vec<DialogueLine>,
        dialogue: Vec<DialogueLine>,
        sfx: Vec<DialogueLine>,
        visual_notes: Option<&'a str>,
    }

    fn panel(
        panel_id: &str,
        scene_id: &str,
        beat_id: &str,
        weight: PanelWeight,
        setting: &str,
        extras: PanelExtras<'_>,
    ) -> MangaPanel {
        MangaPanel {
            panel_id: panel_id.to_owned(),
            scene_id: scene_id.to_owned(),
            beat_refs: vec![beat_id.to_owned()],
            weight,
            setting: setting.to_owned(),
            characters: vec![PanelCharacter {
                seat: 0,
                expression: "grinning".to_owned(),
                action: "points across the table".to_owned(),
            }],
            cards_depicted: Vec::new(),
            narration: extras.narration,
            dialogue: extras.dialogue,
            sfx: extras.sfx,
            visual_notes: extras.visual_notes.map(str::to_owned),
            dramatized: Vec::new(),
        }
    }

    fn script_fixture() -> MangaScript {
        let mut cast_panel = panel(
            "p2",
            "s1",
            "b-cast",
            PanelWeight::Climax,
            "Commander table as a wave of fire sweeps across the battlefield",
            PanelExtras {
                narration: vec![dialogue_line(
                    "n2",
                    DialogueKind::Narration,
                    "Warlord casts Blasphemous Act in round 4, turn 4.",
                    None,
                    None,
                    &["event:101"],
                )],
                dialogue: vec![dialogue_line(
                    "d2",
                    DialogueKind::Quote,
                    QUOTE_TEXT,
                    Some(0),
                    Some(76),
                    &["message:76"],
                )],
                sfx: vec![dialogue_line("s2", DialogueKind::Sfx, "KRAKA-BOOM", None, None, &[])],
                visual_notes: Some("Bold impact lines and flying ash"),
            },
        );
        cast_panel.cards_depicted = vec![CardDepiction {
            card: "Blasphemous Act".to_owned(),
            role: "spell_on_stack".to_owned(),
        }];

        MangaScript {
            schema: "ak.script.v1".to_owned(),
            game_id: "game-1".to_owned(),
            title: "QA Test".to_owned(),
            scenes: vec![
                MangaScene {
                    id: "s1".to_owned(),
                    title: "Opening".to_owned(),
                    summary: "The table settles and the spell lands.".to_owned(),
                    beat_ids: vec!["b-opening".to_owned(), "b-cast".to_owned()],
                    panels: vec![
                        panel(
                            "p1",
                            "s1",
                            "b-opening",
                            PanelWeight::Normal,
                            "Dimly lit commander table in a tavern",
                            PanelExtras {
                                narration: vec![dialogue_line(
                                    "n1",
                                    DialogueKind::Narration,
                                    "The game begins with Warlord and Broker at the table.",
                                    None,
                                    None,
                                    &["event:1"],
                                )],
                                dialogue: Vec::new(),
                                sfx: Vec::new(),
                                visual_notes: Some("Sweeping establishing shot of the table"),
                            },
                        ),
                        cast_panel,
                    ],
                },
                MangaScene {
                    id: "s2".to_owned(),
                    title: "Aftermath".to_owned(),
                    summary: "The loser leaves and the winner stands.".to_owned(),
                    beat_ids: vec!["b-elim".to_owned(), "b-aftermath".to_owned()],
                    panels: vec![
                        panel(
                            "p3",
                            "s2",
                            "b-elim",
                            PanelWeight::Normal,
                            "Quiet table after the smoke clears",
                            PanelExtras {
                                narration: vec![dialogue_line(
                                    "n3",
                                    DialogueKind::Narration,
                                    "Broker loses the game with 0 life.",
                                    None,
                                    None,
                                    &["event:140"],
                                )],
                                dialogue: Vec::new(),
                                sfx: Vec::new(),
                                visual_notes: None,
                            },
                        ),
                        panel(
                            "p4",
                            "s2",
                            "b-aftermath",
                            PanelWeight::Splash,
                            "Warlord alone at the victorious table",
                            PanelExtras {
                                narration: vec![dialogue_line(
                                    "n4",
                                    DialogueKind::Narration,
                                    "Warlord wins the game.",
                                    None,
                                    None,
                                    &["event:170"],
                                )],
                                dialogue: Vec::new(),
                                sfx: Vec::new(),
                                visual_notes: Some("Triumphant low angle"),
                            },
                        ),
                    ],
                },
            ],
        }
    }

    fn fixture() -> Fixture {
        let canon = canon_fixture();
        let treatment = treatment_fixture();
        let script = script_fixture();
        let storyboard = crate::storyboard::build_storyboard(&script);
        let art_bible = crate::art::build_art_bible(&canon);
        let prompts = crate::art::build_panel_prompts(&canon, &script, &storyboard, &art_bible);
        Fixture {
            canon,
            treatment,
            script,
            storyboard,
            prompts,
        }
    }

    fn run(fixture: &Fixture) -> QaReport {
        run_qa(&QaInputs {
            canon: &fixture.canon,
            treatment: &fixture.treatment,
            script: &fixture.script,
            storyboard: Some(&fixture.storyboard),
            prompts: Some(&fixture.prompts),
        })
    }

    fn failed_checks(report: &QaReport) -> Vec<String> {
        report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| format!("{}: {}", check.id, check.message))
            .collect()
    }

    fn assert_fails(report: &QaReport, id: &str) {
        assert!(!report.passed, "expected report to fail");
        let check = report
            .checks
            .iter()
            .find(|check| check.id == id)
            .unwrap_or_else(|| panic!("missing check {id}"));
        assert!(!check.passed, "expected check {id} to fail");
    }

    #[test]
    fn valid_fixture_passes_every_check() {
        let fixture = fixture();
        let report = run(&fixture);
        assert!(report.passed, "unexpected failures: {:?}", failed_checks(&report));
        assert_eq!(report.schema, "ak.qa.v1");
        assert_eq!(report.game_id, "game-1");
    }

    #[test]
    fn quote_text_mismatch_fails() {
        let mut fixture = fixture();
        fixture.script.scenes[0].panels[1].dialogue[0].text = "Totally invented dialogue.".to_owned();
        let report = run(&fixture);
        assert_fails(&report, "script.quotes_match_messages");
    }

    #[test]
    fn ungrounded_card_name_fails() {
        let mut fixture = fixture();
        fixture.script.scenes[0].panels[0].narration[0].text = "Warlord casts Blasphemous Act.".to_owned();
        let report = run(&fixture);
        assert_fails(&report, "script.card_names_grounded");
    }

    #[test]
    fn unsupported_number_fails() {
        let mut fixture = fixture();
        fixture.script.scenes[0].panels[0].narration[0].text = "Warlord rolls 99 on the dice.".to_owned();
        let report = run(&fixture);
        assert_fails(&report, "script.numbers_grounded");
    }

    #[test]
    fn private_fact_in_table_cut_fails() {
        let mut fixture = fixture();
        fixture.canon.beats[1].facts.push(Fact {
            id: "f-private".to_owned(),
            class: FactClass::Reported,
            statement: "Broker privately worries about the wipe.".to_owned(),
            evidence: vec!["private_thought:seat1:3".to_owned()],
            channel: Some(VisibilityChannel::PrivateCommentary),
        });
        let report = run(&fixture);
        assert_fails(&report, "canon.table_cut_privacy");
    }

    #[test]
    fn post_elimination_character_fails() {
        let mut fixture = fixture();
        fixture.script.scenes[1].panels[1].characters.push(PanelCharacter {
            seat: 1,
            expression: "fading".to_owned(),
            action: "reaches for the deck".to_owned(),
        });
        let report = run(&fixture);
        assert_fails(&report, "script.post_elimination_characters");
    }

    #[test]
    fn post_elimination_dramatized_dialogue_fails() {
        let mut fixture = fixture();
        fixture.script.scenes[1].panels[1].dialogue.push(dialogue_line(
            "d-post",
            DialogueKind::DramatizedDialogue,
            "I still have tricks left!",
            Some(1),
            None,
            &[],
        ));
        let report = run(&fixture);
        assert_fails(&report, "script.post_elimination_dialogue");
    }

    #[test]
    fn missing_storyboard_panel_fails() {
        let mut fixture = fixture();
        fixture.storyboard.pages[0].frames.remove(1);
        let report = run(&fixture);
        assert_fails(&report, "storyboard.panel_coverage");
    }

    #[test]
    fn frame_out_of_bounds_fails() {
        let mut fixture = fixture();
        fixture.storyboard.pages[0].frames[0].x = 0.9;
        fixture.storyboard.pages[0].frames[0].width = 0.92;
        let report = run(&fixture);
        assert_fails(&report, "storyboard.frame_bounds");
    }

    #[test]
    fn overlapping_frames_fail() {
        let mut fixture = fixture();
        fixture.storyboard.pages[0].frames[1].y = 0.04;
        let report = run(&fixture);
        assert_fails(&report, "storyboard.no_overlap");
    }

    #[test]
    fn prompt_containing_dialogue_text_fails() {
        let mut fixture = fixture();
        let quote = fixture.script.scenes[0].panels[1].dialogue[0].text.clone();
        fixture.prompts.panels[1].positive.push_str(&format!(" {quote}"));
        let report = run(&fixture);
        assert_fails(&report, "prompts.no_dialogue_text");
    }

    #[test]
    fn directors_cut_allows_inner_monologue_and_private_evidence() {
        let mut fixture = fixture();
        fixture.canon.cut = CutMode::DirectorsCut;
        fixture.canon.beats[1].facts.push(Fact {
            id: "f-private".to_owned(),
            class: FactClass::Reported,
            statement: "Broker privately worries about the wipe.".to_owned(),
            evidence: vec!["private_thought:seat1:3".to_owned()],
            channel: Some(VisibilityChannel::PrivateCommentary),
        });
        fixture.script.scenes[0].panels[1].dialogue.push(dialogue_line(
            "m2",
            DialogueKind::InnerMonologue,
            "The board is mine.",
            Some(0),
            None,
            &["private_thought:seat0:1"],
        ));

        let report = run(&fixture);
        assert!(report.passed, "unexpected failures: {:?}", failed_checks(&report));
    }

    #[test]
    fn storyboard_page_types_are_checked_when_present() {
        let mut no_pages = fixture();
        no_pages.storyboard.pages = Vec::new();
        let report = run(&no_pages);
        assert_fails(&report, "storyboard.pages_nonempty");
        assert_fails(&report, "storyboard.panel_coverage");

        let mut bad_page = fixture();
        bad_page.storyboard.pages.push(StoryboardPage {
            page_number: 99,
            frames: Vec::new(),
        });
        let report = run(&bad_page);
        assert_fails(&report, "storyboard.page_numbers");
    }
}
