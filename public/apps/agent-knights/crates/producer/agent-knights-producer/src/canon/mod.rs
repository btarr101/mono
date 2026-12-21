use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::Path,
};

use agent_knights_artifacts::{
    Beat, BeatKind, CanonLedger, CanonStats, CutMode, Fact, FactClass, LifeTotal, QuoteMessage, SCHEMA_VERSION, SeatInfo,
    SourceCapabilities, VisibilityChannel,
};
use anyhow::{Context, Result, anyhow};
use chrono::DateTime;
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CanonOptions {
    pub directors_cut: bool,
}

#[derive(Clone, Debug)]
struct GameEvent {
    seq: u64,
    time_secs: i64,
    round: u32,
    turn: u32,
    phase: Option<String>,
    kind: String,
    actor: Option<usize>,
    object: Option<String>,
    source: Option<String>,
}

#[derive(Clone, Debug)]
struct ThoughtRecord {
    time_secs: i64,
    seat: usize,
    thought_id: u64,
    text: String,
}

#[derive(Clone, Debug)]
struct HiddenDraw {
    seq: u64,
    time_secs: i64,
    seat: usize,
    card: String,
}

struct ArchiveData {
    game_id: String,
    title: String,
    winner: Option<usize>,
    final_lives: Vec<LifeTotal>,
    seats: Vec<SeatInfo>,
    commander_cards: HashSet<String>,
    max_round: u32,
    final_battlefield: HashSet<String>,
    capabilities: SourceCapabilities,
    stats: CanonStats,
    public_events: Vec<GameEvent>,
    thoughts: Vec<ThoughtRecord>,
    hidden_draws: Vec<HiddenDraw>,
    messages: Vec<QuoteMessage>,
}

pub fn load_archive_canon(archive_dir: &Path, options: &CanonOptions) -> anyhow::Result<CanonLedger> {
    let data = load_archive(archive_dir)?;

    let mut used_ids = BTreeSet::new();
    let mut beats = Vec::new();
    beats.push(build_opening_beat(&data, &mut used_ids));

    for cast in data.public_events.iter().filter(|event| event.kind == "SpellCast") {
        beats.push(build_spell_beat(&data, cast, &mut used_ids));
    }

    beats.extend(build_combat_beats(&data, &mut used_ids));
    beats.extend(build_elimination_beats(&data, &mut used_ids));
    add_board_state_facts(&data, &mut beats);

    if options.directors_cut {
        attach_private_facts(&data, &mut beats);
    }

    beats.sort_by(|a, b| (a.seq_start, a.seq_end, &a.id).cmp(&(b.seq_start, b.seq_end, &b.id)));

    Ok(CanonLedger {
        schema: format!("ak.canon.v{SCHEMA_VERSION}"),
        game_id: data.game_id,
        cut: if options.directors_cut {
            CutMode::DirectorsCut
        } else {
            CutMode::Table
        },
        source: archive_dir.display().to_string(),
        title: data.title,
        winner: data.winner,
        final_lives: data.final_lives,
        seats: data.seats,
        capabilities: data.capabilities,
        stats: data.stats,
        beats,
        messages: data.messages,
    })
}

fn load_archive(archive_dir: &Path) -> Result<ArchiveData> {
    let game_path = archive_dir.join("logs").join("game.json");
    let events_path = archive_dir.join("logs").join("timeline-events.jsonl");
    let transcript_path = archive_dir.join("transcript.md");

    let game_json: Value =
        serde_json::from_str(&fs::read_to_string(&game_path).with_context(|| format!("reading {}", game_path.display()))?)
            .with_context(|| format!("parsing {}", game_path.display()))?;

    let metadata = game_json
        .get("metadata")
        .ok_or_else(|| anyhow!("game.json is missing metadata"))?;
    let setup = game_json.get("setup").unwrap_or(&Value::Null);

    let game_id = metadata
        .get("game_id")
        .and_then(Value::as_str)
        .or_else(|| game_json.get("game_id").and_then(Value::as_str))
        .unwrap_or("unknown-game")
        .to_owned();

    let personalities = setup
        .get("personalities")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let mut seats = parse_seats(metadata, setup, &personalities);
    seats.sort_by_key(|seat| seat.seat);

    let title = if seats.is_empty() {
        "Commander game".to_owned()
    } else {
        let names = seats
            .iter()
            .map(|seat| seat.player_name.as_str())
            .collect::<Vec<_>>()
            .join(" vs ");
        format!("{names} — Commander")
    };

    let winner = metadata
        .get("outcome")
        .and_then(|outcome| outcome.get("seat"))
        .and_then(Value::as_u64)
        .map(|seat| seat as usize);

    let final_lives = parse_final_lives(metadata, &game_json);
    let final_battlefield = game_json
        .get("final_state_summary")
        .and_then(|summary| summary.get("battlefield_names"))
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<HashSet<_>>()
        })
        .unwrap_or_default();

    let commander_cards = seats
        .iter()
        .map(|seat| seat.commander.to_lowercase())
        .filter(|commander| !commander.is_empty())
        .collect::<HashSet<_>>();

    let mut max_round = metadata
        .get("round")
        .and_then(Value::as_u64)
        .map(|round| round as u32)
        .unwrap_or(0);

    let messages = load_messages(&transcript_path)?;
    let message_count = messages.len() as u64;

    let mut stats = CanonStats {
        messages: message_count,
        ..CanonStats::default()
    };
    let mut public_events = Vec::new();
    let mut thoughts = Vec::new();
    let mut hidden_draws = Vec::new();
    let mut has_life_amounts = false;
    let mut has_targets = false;
    let mut has_full_zone_changes = false;

    let events_text = fs::read_to_string(&events_path).with_context(|| format!("reading {}", events_path.display()))?;

    for (line_index, raw_line) in events_text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let value: Value =
            serde_json::from_str(line).with_context(|| format!("{} line {}", events_path.display(), line_index + 1))?;

        let seq = value
            .get("seq")
            .and_then(Value::as_u64)
            .ok_or_else(|| anyhow!("line {} is missing seq", line_index + 1))?;
        let visibility = value.get("visibility_type").and_then(Value::as_str).unwrap_or("public");
        let visibility_seat = value.get("visibility_seat").and_then(Value::as_u64).map(|seat| seat as usize);
        let payload_type = value.get("payload_type").and_then(Value::as_str).unwrap_or("game");
        let occurred_at = value.get("occurred_at").and_then(Value::as_str).map(str::to_owned);
        let payload = value.get("payload").unwrap_or(&Value::Null);

        if visibility == "public" {
            stats.public_events += 1;
        } else if visibility == "seat" {
            stats.seat_events += 1;
        }

        if payload_type == "thought" {
            stats.thoughts += 1;
            let recorded = payload.get("ThoughtRecorded").unwrap_or(payload);
            let created_at = recorded
                .get("created_at")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or(occurred_at);
            let time_secs = created_at
                .as_deref()
                .and_then(parse_rfc3339_secs)
                .ok_or_else(|| anyhow!("thought seq {seq} has no parseable timestamp"))?;
            let Some(seat) = recorded
                .get("seat")
                .and_then(Value::as_u64)
                .or_else(|| value.get("thought_seat").and_then(Value::as_u64))
                .or_else(|| visibility_seat.map(|seat| seat as u64))
            else {
                // A thought with no seat attribution is not safe to attach to
                // seat 0's private commentary.
                continue;
            };
            let seat = seat as usize;
            let thought_id = recorded
                .get("thought_id")
                .and_then(Value::as_u64)
                .or_else(|| value.get("thought_id").and_then(Value::as_u64))
                .unwrap_or(seq);
            let text = recorded.get("text").and_then(Value::as_str).unwrap_or("").trim().to_owned();
            if !text.is_empty() {
                thoughts.push(ThoughtRecord {
                    time_secs,
                    seat,
                    thought_id,
                    text,
                });
            }
            continue;
        }

        let game = payload.get("Game").unwrap_or(payload);
        let kind = game.get("kind").and_then(Value::as_str).unwrap_or("Unknown").to_owned();
        let round = game.get("round").and_then(Value::as_u64).unwrap_or(0) as u32;
        let turn = game.get("turn").and_then(Value::as_u64).unwrap_or(0) as u32;
        let phase = game.get("phase").and_then(Value::as_str).map(str::to_owned);
        let actor = game.get("actor").and_then(Value::as_u64).map(|seat| seat as usize);
        let object = game.get("object").and_then(Value::as_str).map(str::to_owned);
        let source = game.get("source").and_then(Value::as_str).map(str::to_owned);
        if has_amount_field(game) {
            has_life_amounts = true;
        }
        if kind == "BecomesTargeted" || has_target_field(game) {
            has_targets = true;
        }
        if kind == "ZoneChange" && has_zone_field(game) {
            has_full_zone_changes = true;
        }

        let time_secs = occurred_at
            .as_deref()
            .and_then(parse_rfc3339_secs)
            .ok_or_else(|| anyhow!("event seq {seq} has no parseable occurred_at"))?;

        if visibility == "seat"
            && kind == "CardsDrawn"
            && let (Some(seat), Some(card)) = (actor.or(visibility_seat), object.clone())
        {
            stats.hidden_draws += 1;
            hidden_draws.push(HiddenDraw {
                seq,
                time_secs,
                seat,
                card,
            });
        }

        if visibility == "public" {
            public_events.push(GameEvent {
                seq,
                time_secs,
                round,
                turn,
                phase,
                kind,
                actor,
                object,
                source,
            });
        }
    }

    public_events.sort_by_key(|event| event.seq);
    hidden_draws.sort_by_key(|draw| draw.seq);

    if max_round == 0 {
        max_round = public_events.iter().map(|event| event.round).max().unwrap_or(0);
    }

    let capabilities = SourceCapabilities {
        has_committed_actions: false,
        has_life_amounts,
        has_snapshots: false,
        has_targets,
        has_full_zone_changes,
    };

    Ok(ArchiveData {
        game_id,
        title,
        winner,
        final_lives,
        seats,
        commander_cards,
        max_round,
        final_battlefield,
        capabilities,
        stats,
        public_events,
        thoughts,
        hidden_draws,
        messages,
    })
}

fn has_amount_field(game: &Value) -> bool {
    ["amount", "life", "life_before", "life_after", "damage"]
        .iter()
        .any(|key| game.get(*key).is_some_and(|value| !value.is_null()))
}

fn has_target_field(game: &Value) -> bool {
    ["target", "targets"]
        .iter()
        .any(|key| game.get(*key).is_some_and(|value| !value.is_null()))
}

fn has_zone_field(game: &Value) -> bool {
    ["from", "to", "from_zone", "to_zone"]
        .iter()
        .any(|key| game.get(*key).is_some_and(|value| !value.is_null()))
}

fn parse_seats(metadata: &Value, setup: &Value, personalities: &serde_json::Map<String, Value>) -> Vec<SeatInfo> {
    let mut seats = Vec::new();

    if let Some(metadata_seats) = metadata.get("seats").and_then(Value::as_array) {
        for (index, seat_value) in metadata_seats.iter().enumerate() {
            let seat = seat_value
                .get("seat")
                .and_then(Value::as_u64)
                .map(|seat| seat as usize)
                .unwrap_or(index);
            let player_name = seat_value
                .get("player_name")
                .and_then(Value::as_str)
                .unwrap_or("Unknown")
                .to_owned();
            let deck_name = seat_value
                .get("deck_name")
                .and_then(Value::as_str)
                .unwrap_or("Unknown deck")
                .to_owned();
            let commander = seat_value
                .get("commanders")
                .and_then(Value::as_array)
                .and_then(|commanders| commanders.first())
                .and_then(Value::as_str)
                .or_else(|| seat_value.get("commander").and_then(Value::as_str))
                .unwrap_or("Unknown commander")
                .to_owned();
            let personality = personalities.get(&player_name).and_then(Value::as_str).map(str::to_owned);
            seats.push(SeatInfo {
                seat,
                player_name,
                deck_name,
                commander,
                personality,
            });
        }
    }

    if seats.is_empty() {
        let names = setup
            .get("player_names")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let decks = setup.get("deck_names").and_then(Value::as_array).cloned().unwrap_or_default();
        let commanders = setup.get("commanders").and_then(Value::as_array).cloned().unwrap_or_default();
        for (index, name) in names.iter().enumerate() {
            let player_name = name.as_str().unwrap_or("Unknown").to_owned();
            let deck_name = decks.get(index).and_then(Value::as_str).unwrap_or("Unknown deck").to_owned();
            let commander = commanders
                .get(index)
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(Value::as_str)
                .or_else(|| {
                    setup
                        .get("commanders")
                        .and_then(|list| list.get(index))
                        .and_then(Value::as_str)
                })
                .unwrap_or("Unknown commander")
                .to_owned();
            let personality = personalities.get(&player_name).and_then(Value::as_str).map(str::to_owned);
            seats.push(SeatInfo {
                seat: index,
                player_name,
                deck_name,
                commander,
                personality,
            });
        }
    }

    seats
}

fn parse_final_lives(metadata: &Value, game_json: &Value) -> Vec<LifeTotal> {
    let mut lives = Vec::new();
    if let Some(entries) = metadata.get("seat_lives").and_then(Value::as_array) {
        for entry in entries {
            if let (Some(seat), Some(life)) = (
                entry.get("seat").and_then(Value::as_u64),
                entry.get("life").and_then(Value::as_i64),
            ) {
                lives.push(LifeTotal {
                    seat: seat as usize,
                    life: life as i32,
                });
            }
        }
    }
    if lives.is_empty()
        && let Some(players) = game_json
            .get("final_state_summary")
            .and_then(|summary| summary.get("players"))
            .and_then(Value::as_array)
    {
        for entry in players {
            if let (Some(seat), Some(life)) = (
                entry.get("seat").and_then(Value::as_u64),
                entry.get("life").and_then(Value::as_i64),
            ) {
                lives.push(LifeTotal {
                    seat: seat as usize,
                    life: life as i32,
                });
            }
        }
    }
    lives.sort_by_key(|entry| entry.seat);
    lives
}

fn load_messages(transcript_path: &Path) -> Result<Vec<QuoteMessage>> {
    if !transcript_path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(transcript_path).with_context(|| format!("reading {}", transcript_path.display()))?;
    let mut messages = Vec::new();
    let mut round = 0u32;
    let mut turn = 0u32;

    for raw_line in text.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(header) = line.strip_prefix("## Round ") {
            if let Some((round_part, turn_part)) = header.split_once(", Turn ") {
                round = round_part.trim().parse().unwrap_or(round);
                turn = turn_part.trim().parse().unwrap_or(turn);
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("- **#") else {
            continue;
        };
        let Some((id_part, rest)) = rest.split_once(' ') else {
            continue;
        };
        let Ok(message_id) = id_part.parse::<u64>() else {
            continue;
        };
        let Some((player_name, rest)) = rest.split_once("** (") else {
            continue;
        };
        let Some((meta, message_text)) = rest.split_once("): ") else {
            continue;
        };
        let parts = meta.splitn(3, ", ").collect::<Vec<_>>();
        if parts.len() != 3 {
            continue;
        }
        let seat = parts[0].trim().strip_prefix("seat ").unwrap_or("0");
        let Ok(seat) = seat.parse::<usize>() else {
            continue;
        };
        let phase = match parts[1].trim() {
            "None" => None,
            phase => Some(phase.to_owned()),
        };
        let timestamp = Some(parts[2].trim().to_owned());
        messages.push(QuoteMessage {
            message_id,
            seat,
            player_name: player_name.to_owned(),
            round,
            turn,
            phase,
            timestamp,
            text: message_text.to_owned(),
        });
    }

    Ok(messages)
}

fn parse_rfc3339_secs(value: &str) -> Option<i64> { DateTime::parse_from_rfc3339(value).ok().map(|time| time.timestamp()) }

fn parse_time_of_day(value: &str) -> Option<i64> {
    let trimmed = value.trim().trim_end_matches('Z');
    let base = trimmed.split('.').next()?;
    let mut parts = base.split(':');
    let hours: i64 = parts.next()?.parse().ok()?;
    let minutes: i64 = parts.next()?.parse().ok()?;
    let seconds: i64 = parts.next()?.parse().ok()?;
    Some(hours * 3600 + minutes * 60 + seconds)
}

fn message_times(messages: &[QuoteMessage]) -> HashMap<u64, i64> {
    messages
        .iter()
        .filter_map(|message| {
            message
                .timestamp
                .as_deref()
                .and_then(parse_time_of_day)
                .map(|seconds| (message.message_id, seconds))
        })
        .collect()
}

fn message_distance_to_range(start: i64, end: i64, message_time: i64) -> i64 {
    let start_day = start.div_euclid(86_400);
    let end_day = end.div_euclid(86_400);
    let mut best = i64::MAX;
    for day in [start_day - 1, start_day, start_day + 1, end_day - 1, end_day, end_day + 1] {
        let candidate = day * 86_400 + message_time;
        let distance = if candidate < start {
            start - candidate
        } else if candidate > end {
            candidate - end
        } else {
            0
        };
        best = best.min(distance);
    }
    best
}

fn event_time_range(events: &[GameEvent], seq_start: u64, seq_end: u64) -> Option<(i64, i64)> {
    let mut range: Option<(i64, i64)> = None;
    for event in events {
        if event.seq >= seq_start && event.seq <= seq_end {
            range = Some(match range {
                None => (event.time_secs, event.time_secs),
                Some((start, end)) => (start.min(event.time_secs), end.max(event.time_secs)),
            });
        }
    }
    range
}

fn attach_messages(
    events: &[GameEvent],
    messages: &[QuoteMessage],
    times: &HashMap<u64, i64>,
    seq_start: u64,
    seq_end: u64,
) -> Vec<u64> {
    let Some((start, end)) = event_time_range(events, seq_start, seq_end) else {
        return Vec::new();
    };
    let mut candidates = messages
        .iter()
        .filter_map(|message| {
            let message_time = times.get(&message.message_id)?;
            let distance = message_distance_to_range(start, end, *message_time);
            (distance <= 60).then_some((distance, message.message_id))
        })
        .collect::<Vec<_>>();
    candidates.sort();
    candidates.truncate(8);
    let mut ids = candidates.into_iter().map(|(_, message_id)| message_id).collect::<Vec<_>>();
    ids.sort_unstable();
    ids
}

fn seat_name(seats: &[SeatInfo], seat: usize) -> String {
    seats
        .iter()
        .find(|info| info.seat == seat)
        .map(|info| info.player_name.clone())
        .unwrap_or_else(|| format!("Seat {seat}"))
}

fn slugify(text: &str) -> String {
    let mut slug = String::new();
    let mut last_was_dash = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_was_dash = false;
        } else if !last_was_dash && !slug.is_empty() {
            slug.push('-');
            last_was_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() { "beat".to_owned() } else { slug }
}

fn unique_beat_id(used: &mut BTreeSet<String>, base: String, seq_start: u64) -> String {
    if used.insert(base.clone()) {
        return base;
    }
    let with_seq = format!("{base}-{seq_start}");
    if used.insert(with_seq.clone()) {
        return with_seq;
    }
    let mut suffix = 2u64;
    loop {
        let candidate = format!("{base}-{seq_start}-{suffix}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        suffix += 1;
    }
}

fn push_fact(
    beat_id: &str,
    facts: &mut Vec<Fact>,
    class: FactClass,
    statement: String,
    evidence: Vec<String>,
    channel: Option<VisibilityChannel>,
) {
    let index = facts.len() + 1;
    facts.push(Fact {
        id: format!("{beat_id}-f{index}"),
        class,
        statement,
        evidence,
        channel,
    });
}

fn build_opening_beat(data: &ArchiveData, used: &mut BTreeSet<String>) -> Beat {
    let beat_id = unique_beat_id(used, "r0t0-opening".to_owned(), 0);
    let mut facts = Vec::new();
    let mut cards = Vec::new();
    let mut actors = Vec::new();

    for seat in &data.seats {
        actors.push(seat.seat);
        if !seat.commander.is_empty() && seat.commander != "Unknown commander" {
            cards.push(seat.commander.clone());
        }
        push_fact(
            &beat_id,
            &mut facts,
            FactClass::Observed,
            format!(
                "{} plays {} with commander {}.",
                seat.player_name, seat.deck_name, seat.commander
            ),
            vec![format!("game:setup:seat{}", seat.seat)],
            None,
        );
        if let Some(personality) = &seat.personality {
            push_fact(
                &beat_id,
                &mut facts,
                FactClass::Observed,
                format!("{}'s table personality: {}.", seat.player_name, personality),
                vec![format!("game:setup:personality:{}", seat.seat)],
                None,
            );
        }
    }

    let greetings = data
        .messages
        .iter()
        .filter(|message| message.round == 0)
        .map(|message| message.message_id)
        .collect::<Vec<_>>();

    Beat {
        id: beat_id,
        kind: BeatKind::Opening,
        title: "Opening table".to_owned(),
        summary: format!(
            "The {}-seat Commander table opens with commanders and greetings.",
            data.seats.len()
        ),
        round: 0,
        turn: 0,
        phase: None,
        seq_start: 0,
        seq_end: 0,
        actors,
        cards,
        facts,
        message_ids: greetings,
        visibility: VisibilityChannel::Public,
        significance: 55,
    }
}

fn build_spell_beat(data: &ArchiveData, cast: &GameEvent, used: &mut BTreeSet<String>) -> Beat {
    let spell = cast.object.clone().unwrap_or_else(|| "Unknown spell".to_owned());
    let caster_seat = cast.actor;
    let base_id = format!("r{}t{}-{}", cast.round, cast.turn, slugify(&spell));
    let beat_id = unique_beat_id(used, base_id, cast.seq);

    let related = data
        .public_events
        .iter()
        .filter(|event| {
            event.round == cast.round
                && event.turn == cast.turn
                && event.phase == cast.phase
                && (event.object.as_deref() == Some(spell.as_str()) || event.source.as_deref() == Some(spell.as_str()))
        })
        .collect::<Vec<_>>();

    let seq_start = related.iter().map(|event| event.seq).min().unwrap_or(cast.seq);
    let seq_end = related.iter().map(|event| event.seq).max().unwrap_or(cast.seq);

    let caster_name = caster_seat.map(|seat| seat_name(&data.seats, seat));
    let mut facts = Vec::new();
    let mut cards = vec![spell.clone()];
    let mut actors = BTreeSet::new();
    if let Some(seat) = caster_seat {
        actors.insert(seat);
    }

    let caster_phrase = match &caster_name {
        Some(caster_name) => format!("{caster_name} casts {spell}"),
        None => format!("An unattributed source casts {spell}"),
    };
    push_fact(
        &beat_id,
        &mut facts,
        FactClass::Observed,
        format!("{caster_phrase} in round {}, turn {}.", cast.round, cast.turn),
        vec![format!("event:{}", cast.seq)],
        None,
    );

    let targeted = related
        .iter()
        .filter(|event| event.kind == "BecomesTargeted" && event.source.as_deref() == Some(&spell))
        .collect::<Vec<_>>();
    for event in &targeted {
        if let Some(target) = &event.object {
            push_fact(
                &beat_id,
                &mut facts,
                FactClass::Observed,
                format!("{} targets {}.", spell, target),
                vec![format!("event:{}", event.seq)],
                None,
            );
            if !cards.contains(target) {
                cards.push(target.clone());
            }
        }
    }

    let damage_events = related
        .iter()
        .filter(|event| {
            event.kind == "Damage" && (event.object.as_deref() == Some(&spell) || event.source.as_deref() == Some(&spell))
        })
        .collect::<Vec<_>>();
    if !damage_events.is_empty() {
        let evidence = damage_events.iter().map(|event| format!("event:{}", event.seq)).collect();
        push_fact(
            &beat_id,
            &mut facts,
            FactClass::Observed,
            format!("{} deals damage (amount not present in this export).", spell),
            evidence,
            None,
        );
    }

    let destroy_events = related
        .iter()
        .filter(|event| {
            event.kind == "Destroy" && (event.object.as_deref() == Some(&spell) || event.source.as_deref() == Some(&spell))
        })
        .collect::<Vec<_>>();
    for event in &destroy_events {
        let Some(object) = &event.object else {
            continue;
        };
        let owner = event.actor.or(caster_seat);
        if let Some(owner) = owner {
            actors.insert(owner);
        }
        if !cards.contains(object) {
            cards.push(object.clone());
        }
        let statement = match owner {
            Some(owner) => format!("{}'s {} is destroyed by {}.", seat_name(&data.seats, owner), object, spell),
            None => format!("{} is destroyed by {spell} (owner unknown).", object),
        };
        push_fact(
            &beat_id,
            &mut facts,
            FactClass::Observed,
            statement,
            vec![format!("event:{}", event.seq)],
            None,
        );
    }

    let sacrifice_events = related
        .iter()
        .filter(|event| {
            event.kind == "Sacrifice" && (event.object.as_deref() == Some(&spell) || event.source.as_deref() == Some(&spell))
        })
        .collect::<Vec<_>>();
    for event in &sacrifice_events {
        let Some(object) = &event.object else {
            continue;
        };
        let owner = event.actor.or(caster_seat);
        if let Some(owner) = owner {
            actors.insert(owner);
        }
        if !cards.contains(object) {
            cards.push(object.clone());
        }
        let statement = match owner {
            Some(owner) => format!("{} sacrifices {} (source: {}).", seat_name(&data.seats, owner), object, spell),
            None => format!("{} is sacrificed (source: {spell}; owner unknown).", object),
        };
        push_fact(
            &beat_id,
            &mut facts,
            FactClass::Observed,
            statement,
            vec![format!("event:{}", event.seq)],
            None,
        );
    }

    let resolutions = related
        .iter()
        .filter(|event| {
            event.kind == "SpellResolved" && (event.object.as_deref() == Some(&spell) || event.source.as_deref() == Some(&spell))
        })
        .collect::<Vec<_>>();
    for event in &resolutions {
        push_fact(
            &beat_id,
            &mut facts,
            FactClass::Observed,
            format!("{} resolves.", spell),
            vec![format!("event:{}", event.seq)],
            None,
        );
    }

    let message_times = message_times(&data.messages);
    let message_ids = attach_messages(&data.public_events, &data.messages, &message_times, seq_start, seq_end);

    let is_commander = data.commander_cards.contains(&spell.to_lowercase());
    let affected_seats = destroy_events
        .iter()
        .chain(sacrifice_events.iter())
        .filter_map(|event| event.actor)
        .filter(|seat| caster_seat.is_none_or(|caster| *seat != caster))
        .collect::<BTreeSet<_>>()
        .len() as u32;

    let mut significance = 30u32;
    if is_commander {
        significance += 55;
    }
    if !resolutions.is_empty() {
        significance += 6;
    }
    significance += (targeted.len() as u32).min(3) * 6;
    if !targeted.is_empty() {
        significance += 10;
    }
    significance += (damage_events.len() as u32).min(15) * 6;
    significance += (destroy_events.len() as u32).min(3) * 10;
    significance += (sacrifice_events.len() as u32).min(3) * 10;
    significance += affected_seats.min(3) * 12;
    if affected_seats >= 2 {
        significance += 15;
    }
    significance += (message_ids.len() as u32).min(6) * 3;
    if data.final_battlefield.contains(&spell) && cast.round + 2 >= data.max_round {
        significance += 50;
    }
    if cast.round == data.max_round && data.max_round > 0 {
        significance += 25;
    }
    if caster_seat.is_some_and(|caster| data.winner == Some(caster)) && cast.round == data.max_round && data.max_round > 0 {
        significance += 20;
    }

    let mut summary_parts = vec![format!("{caster_phrase} in round {}, turn {}", cast.round, cast.turn)];
    if !targeted.is_empty() {
        summary_parts.push(format!(
            "targeting {}",
            targeted
                .iter()
                .filter_map(|event| event.object.as_deref())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !damage_events.is_empty() {
        summary_parts.push("damage is dealt".to_owned());
    }
    if !sacrifice_events.is_empty() {
        summary_parts.push(format!("{} sacrifice(s) follow", sacrifice_events.len()));
    }
    if !destroy_events.is_empty() {
        summary_parts.push(format!("{} permanent(s) destroyed", destroy_events.len()));
    }
    if !resolutions.is_empty() {
        summary_parts.push("the spell resolves".to_owned());
    }

    Beat {
        id: beat_id,
        kind: BeatKind::Spell,
        title: match &caster_name {
            Some(caster_name) => format!("{caster_name} casts {spell}"),
            None => format!("Unattributed cast: {spell}"),
        },
        summary: format!("{}.", summary_parts.join("; ")),
        round: cast.round,
        turn: cast.turn,
        phase: cast.phase.clone(),
        seq_start,
        seq_end,
        actors: actors.into_iter().collect(),
        cards,
        facts,
        message_ids,
        visibility: VisibilityChannel::Public,
        significance,
    }
}

/// Attach a derived per-beat battlefield snapshot so the manga can show the
/// board state after every beat (lands are omitted; every permanent, token,
/// and commander is tracked from EnterBattlefield/Sacrifice/Destroy/Leaves).
fn add_board_state_facts(data: &ArchiveData, beats: &mut [Beat]) {
    let land_names = data
        .public_events
        .iter()
        .filter(|event| event.kind == "LandPlayed")
        .filter_map(|event| event.object.clone())
        .collect::<HashSet<_>>();
    for beat in beats {
        let board = board_state_at(&data.public_events, beat.seq_end, &land_names);
        let mut parts = Vec::with_capacity(data.seats.len());
        for seat in &data.seats {
            let permanents = board
                .get(&seat.seat)
                .map(|board| board.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            if permanents.is_empty() {
                parts.push(format!("{}: empty", seat.player_name));
            } else {
                parts.push(format!("{}: {}", seat.player_name, permanents.join(", ")));
            }
        }
        push_fact(
            &beat.id,
            &mut beat.facts,
            FactClass::Derived,
            format!("Board state — {}.", parts.join("; ")),
            vec![format!("derived:board_state:{}", beat.seq_end)],
            None,
        );
    }
}

fn board_state_at(events: &[GameEvent], up_to_seq: u64, land_names: &HashSet<String>) -> BTreeMap<usize, BTreeSet<String>> {
    let mut counts: HashMap<(usize, String), usize> = HashMap::new();
    for event in events {
        if event.seq > up_to_seq {
            break;
        }
        let Some(object) = event.object.as_ref().filter(|object| !land_names.contains(*object)) else {
            continue;
        };
        let Some(actor) = event.actor else {
            continue;
        };
        match event.kind.as_str() {
            "EnterBattlefield" => {
                *counts.entry((actor, object.clone())).or_default() += 1;
            }
            "Sacrifice" | "Destroy" | "ObjectLeavesGame" => {
                let key = (actor, object.clone());
                if let Some(count) = counts.get_mut(&key) {
                    if *count > 1 {
                        *count -= 1;
                    } else {
                        counts.remove(&key);
                    }
                }
            }
            _ => {}
        }
    }
    let mut board: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    for ((seat, object), count) in counts {
        if count > 0 {
            board.entry(seat).or_default().insert(object);
        }
    }
    board
}

fn build_owner_map(events: &[GameEvent], up_to_seq: u64) -> HashMap<String, usize> {
    let mut owners = HashMap::new();
    for event in events {
        if event.seq > up_to_seq {
            break;
        }
        let Some(object) = &event.object else {
            continue;
        };
        let Some(actor) = event.actor else {
            continue;
        };
        match event.kind.as_str() {
            "SpellCast" | "ZoneChange" | "EnterBattlefield" | "CreateTokens" => {
                owners.insert(object.clone(), actor);
            }
            _ => {}
        }
    }
    owners
}

fn infer_attacker(owners: &HashMap<String, usize>, attackers: &[&GameEvent], defender: Option<usize>) -> Option<usize> {
    let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
    for event in attackers {
        let Some(object) = &event.object else {
            continue;
        };
        if let Some(seat) = owners.get(object)
            && Some(*seat) != defender
        {
            *counts.entry(*seat).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .max_by(|(seat_a, count_a), (seat_b, count_b)| count_a.cmp(count_b).then_with(|| seat_b.cmp(seat_a)))
        .map(|(seat, _)| seat)
}

fn build_combat_beats(data: &ArchiveData, used: &mut BTreeSet<String>) -> Vec<Beat> {
    let mut groups: BTreeMap<(u32, u32, Option<String>), Vec<&GameEvent>> = BTreeMap::new();
    for event in &data.public_events {
        if event.kind == "CreatureAttackedAndUnblocked" {
            groups
                .entry((event.round, event.turn, event.phase.clone()))
                .or_default()
                .push(event);
        }
    }

    let message_times = message_times(&data.messages);
    let mut beats = Vec::new();

    for ((round, turn, phase), mut attack_events) in groups {
        attack_events.sort_by_key(|event| event.seq);
        let first_attack = attack_events[0];
        let last_attack_seq = attack_events.iter().map(|event| event.seq).max().unwrap_or(first_attack.seq);
        let defender = attack_events.iter().find_map(|event| event.actor);

        let combat_events = data
            .public_events
            .iter()
            .filter(|event| {
                event.round == round && event.turn == turn && event.phase == phase && matches_combat_event(&event.kind)
            })
            .collect::<Vec<_>>();
        let relevant = if combat_events.is_empty() {
            attack_events.clone()
        } else {
            let mut combined = combat_events;
            for attack in &attack_events {
                if !combined.iter().any(|event| event.seq == attack.seq) {
                    combined.push(attack);
                }
            }
            combined
        };

        let seq_start = relevant.iter().map(|event| event.seq).min().unwrap_or(first_attack.seq);
        let seq_end = relevant.iter().map(|event| event.seq).max().unwrap_or(last_attack_seq);

        let owners = build_owner_map(&data.public_events, seq_end);
        let attacker = infer_attacker(&owners, &attack_events, defender);

        let mut cards = Vec::new();
        for attack in &attack_events {
            if let Some(object) = &attack.object
                && !cards.contains(object)
            {
                cards.push(object.clone());
            }
        }

        let mut actors = BTreeSet::new();
        if let Some(seat) = attacker {
            actors.insert(seat);
        }
        if let Some(seat) = defender {
            actors.insert(seat);
        }

        let base = format!("r{round}t{turn}-combat");
        let beat_id = unique_beat_id(used, base, seq_start);
        let mut facts = Vec::new();
        let attacker_name = attacker.map(|seat| seat_name(&data.seats, seat));
        let defender_name = defender.map(|seat| seat_name(&data.seats, seat));
        let attack_evidence = attack_events
            .iter()
            .map(|event| format!("event:{}", event.seq))
            .collect::<Vec<_>>();
        let attacker_count = attack_events.len();
        let unblocked = unblocked_creature_phrase(attacker_count);
        let attack_verb = if attacker_count == 1 { "attacks" } else { "attack" };

        let attack_statement = match (&attacker_name, &defender_name) {
            (Some(attacker_name), Some(defender_name)) => {
                format!("{} attacks {} with {}.", attacker_name, defender_name, unblocked)
            }
            (None, Some(defender_name)) => format!("{} is attacked by {}.", defender_name, unblocked),
            _ => format!("{} {}", unblocked, attack_verb),
        };
        push_fact(
            &beat_id,
            &mut facts,
            FactClass::Observed,
            attack_statement.clone(),
            attack_evidence,
            None,
        );

        let damage_events = relevant.iter().filter(|event| event.kind == "Damage").collect::<Vec<_>>();
        if !damage_events.is_empty() {
            let evidence = damage_events.iter().map(|event| format!("event:{}", event.seq)).collect();
            let statement = match &attacker_name {
                Some(name) => format!(
                    "{}'s attacking creatures deal damage (amount not present in this export).",
                    name
                ),
                None => "The attacking creatures deal damage (amount not present in this export).".to_owned(),
            };
            push_fact(&beat_id, &mut facts, FactClass::Observed, statement, evidence, None);
        }

        let life_loss_events = relevant.iter().filter(|event| event.kind == "LifeLoss").collect::<Vec<_>>();
        if !life_loss_events.is_empty() {
            let evidence = life_loss_events.iter().map(|event| format!("event:{}", event.seq)).collect();
            push_fact(
                &beat_id,
                &mut facts,
                FactClass::Observed,
                "Life loss is recorded during combat (amount not present in this export).".to_owned(),
                evidence,
                None,
            );
        }

        let loss_events = relevant
            .iter()
            .filter(|event| event.kind == "PlayerLosesGame")
            .collect::<Vec<_>>();
        for loss in &loss_events {
            if let Some(seat) = loss.actor {
                push_fact(
                    &beat_id,
                    &mut facts,
                    FactClass::Observed,
                    format!("{} loses the game.", seat_name(&data.seats, seat)),
                    vec![format!("event:{}", loss.seq)],
                    None,
                );
            }
        }

        let message_ids = attach_messages(&data.public_events, &data.messages, &message_times, seq_start, seq_end);

        let mut significance = 45u32;
        significance += (attacker_count as u32).min(6) * 3;
        if !damage_events.is_empty() {
            significance += 5;
        }
        if !loss_events.is_empty() {
            significance += 60;
        }

        let title = match (&attacker_name, &defender_name) {
            (Some(attacker_name), Some(defender_name)) => {
                format!("{} attacks {}", attacker_name, defender_name)
            }
            (None, Some(defender_name)) => format!("{} under attack", defender_name),
            _ => "Combat".to_owned(),
        };
        let summary = match &defender_name {
            Some(defender_name) if !loss_events.is_empty() => format!(
                "{} {} {}; {} loses the game.",
                unblocked, attack_verb, defender_name, defender_name
            ),
            Some(defender_name) => format!("{} {} {} in combat.", unblocked, attack_verb, defender_name),
            None => format!("{} {} in combat.", unblocked, attack_verb),
        };

        beats.push(Beat {
            id: beat_id,
            kind: BeatKind::Combat,
            title,
            summary,
            round,
            turn,
            phase,
            seq_start,
            seq_end,
            actors: actors.into_iter().collect(),
            cards,
            facts,
            message_ids,
            visibility: VisibilityChannel::Public,
            significance,
        });
    }

    beats
}

fn matches_combat_event(kind: &str) -> bool {
    [
        "CreatureAttacked",
        "CreatureAttackedAndUnblocked",
        "PlayerAttackDeclaration",
        "DeclareBlockersAutoResolved",
        "Damage",
        "LifeLoss",
        "PlayerLosesGame",
    ]
    .contains(&kind)
}

fn build_elimination_beats(data: &ArchiveData, used: &mut BTreeSet<String>) -> Vec<Beat> {
    let message_times = message_times(&data.messages);
    let mut beats = Vec::new();
    let losses = data
        .public_events
        .iter()
        .enumerate()
        .filter(|(_, event)| event.kind == "PlayerLosesGame")
        .collect::<Vec<_>>();

    for (loss_index, (event_index, loss)) in losses.iter().enumerate() {
        let Some(seat) = loss.actor else {
            continue;
        };
        let mut seq_end = loss.seq;
        let mut check_index = *event_index + 1;
        while let Some(next) = data.public_events.get(check_index) {
            if next.kind == "ObjectLeavesGame"
                && next.actor == Some(seat)
                && next.round == loss.round
                && next.turn == loss.turn
                && next.phase == loss.phase
            {
                seq_end = next.seq;
                check_index += 1;
            } else {
                break;
            }
        }

        let player_name = seat_name(&data.seats, seat);
        let base = format!("r{}t{}-elimination-{}", loss.round, loss.turn, slugify(&player_name));
        let beat_id = unique_beat_id(used, base, loss.seq);
        let mut facts = Vec::new();

        push_fact(
            &beat_id,
            &mut facts,
            FactClass::Observed,
            format!("{} loses the game in round {}, turn {}.", player_name, loss.round, loss.turn),
            vec![format!("event:{}", loss.seq)],
            None,
        );
        push_fact(
            &beat_id,
            &mut facts,
            FactClass::Derived,
            format!("{} player eliminated from the game.", ordinal_word(loss_index + 1)),
            vec![format!("event:{}", loss.seq)],
            None,
        );

        let combat_start = data
            .public_events
            .iter()
            .filter(|event| {
                event.round == loss.round
                    && event.turn == loss.turn
                    && event.phase == loss.phase
                    && event.seq <= loss.seq
                    && matches_combat_event(&event.kind)
            })
            .map(|event| event.seq)
            .min()
            .unwrap_or(loss.seq);
        let message_ids = attach_messages(&data.public_events, &data.messages, &message_times, combat_start, seq_end);

        beats.push(Beat {
            id: beat_id,
            kind: BeatKind::Elimination,
            title: format!("{} eliminated", player_name),
            summary: format!("{} loses the game in round {}, turn {}.", player_name, loss.round, loss.turn),
            round: loss.round,
            turn: loss.turn,
            phase: loss.phase.clone(),
            seq_start: loss.seq,
            seq_end,
            actors: vec![seat],
            cards: Vec::new(),
            facts,
            message_ids,
            visibility: VisibilityChannel::Public,
            significance: 140,
        });
    }

    beats
}

fn unblocked_creature_phrase(count: usize) -> String {
    let noun = if count == 1 { "creature" } else { "creatures" };
    format!("{count} unblocked {noun}")
}

fn ordinal_word(ordinal: usize) -> &'static str {
    match ordinal {
        1 => "First",
        2 => "Second",
        3 => "Third",
        4 => "Fourth",
        5 => "Fifth",
        _ => "Later",
    }
}

fn attach_private_facts(data: &ArchiveData, beats: &mut [Beat]) {
    for beat in beats {
        if beat.kind == BeatKind::Opening {
            continue;
        }
        let Some((start, end)) = event_time_range(&data.public_events, beat.seq_start, beat.seq_end) else {
            continue;
        };

        let card_names = beat.cards.iter().map(|card| card.to_lowercase()).collect::<Vec<_>>();

        let mut thought_candidates = data
            .thoughts
            .iter()
            .filter_map(|thought| {
                let distance = absolute_range_distance(start, end, thought.time_secs);
                if distance > 60 {
                    return None;
                }
                let text_lower = thought.text.to_lowercase();
                let mentions_card = card_names.iter().any(|card| !card.is_empty() && text_lower.contains(card));
                let actor_match = beat.actors.contains(&thought.seat);
                if !actor_match && !mentions_card && distance > 10 {
                    return None;
                }
                let mut score = 60 - distance as u32;
                if actor_match {
                    score += 80;
                }
                if mentions_card {
                    score += 80;
                }
                Some((score, thought.clone()))
            })
            .collect::<Vec<_>>();
        thought_candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.thought_id.cmp(&b.1.thought_id)));

        let mut draw_candidates = data
            .hidden_draws
            .iter()
            .filter_map(|draw| {
                let distance = absolute_range_distance(start, end, draw.time_secs);
                if distance > 60 {
                    return None;
                }
                let actor_match = beat.actors.contains(&draw.seat);
                let card_match = card_names.contains(&draw.card.to_lowercase());
                if !actor_match && !card_match && distance > 15 {
                    return None;
                }
                let mut score = 60 - distance as u32;
                if distance <= 15 {
                    score += 20;
                }
                if actor_match {
                    score += 80;
                }
                if card_match {
                    score += 120;
                }
                Some((score, draw.clone()))
            })
            .collect::<Vec<_>>();
        draw_candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.seq.cmp(&b.1.seq)));

        let mut selected_thoughts = Vec::new();
        let mut selected_draws = Vec::new();
        match (thought_candidates.first(), draw_candidates.first()) {
            (Some(_), Some(_)) => {
                selected_thoughts.push(&thought_candidates[0].1);
                selected_draws.push(&draw_candidates[0].1);
            }
            (Some(_), None) => {
                selected_thoughts.extend(thought_candidates.iter().take(2).map(|(_, thought)| thought));
            }
            (None, Some(_)) => {
                selected_draws.extend(draw_candidates.iter().take(2).map(|(_, draw)| draw));
            }
            (None, None) => {}
        }

        for thought in selected_thoughts {
            let evidence = format!("private_thought:seat{}:T{}", thought.seat, thought.thought_id);
            push_fact(
                &beat.id,
                &mut beat.facts,
                FactClass::Reported,
                thought.text.clone(),
                vec![evidence],
                Some(VisibilityChannel::PrivateCommentary),
            );
        }
        for draw in selected_draws {
            let player_name = seat_name(&data.seats, draw.seat);
            push_fact(
                &beat.id,
                &mut beat.facts,
                FactClass::Reported,
                format!("{} draws {} (hidden draw).", player_name, draw.card),
                vec![format!("event:{}", draw.seq)],
                Some(VisibilityChannel::PrivateCommentary),
            );
        }
    }
}

fn absolute_range_distance(start: i64, end: i64, time: i64) -> i64 {
    if time < start {
        start - time
    } else if time > end {
        time - end
    } else {
        0
    }
}

pub fn canon_markdown(canon: &CanonLedger) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Canon — {}\n\n", canon.title));
    out.push_str(&format!("- Schema: `{}`\n", canon.schema));
    out.push_str(&format!("- Game: `{}`\n", canon.game_id));
    out.push_str(&format!("- Cut: `{:?}`\n", canon.cut));
    out.push_str(&format!("- Source: `{}`\n", canon.source));
    match canon.winner {
        Some(seat) => out.push_str(&format!("- Winner: seat {} ({})\n", seat, seat_lookup(&canon.seats, seat))),
        None => out.push_str("- Winner: none recorded\n"),
    }
    if !canon.final_lives.is_empty() {
        let lives = canon
            .final_lives
            .iter()
            .map(|entry| format!("seat {}: {}", entry.seat, entry.life))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("- Final lives: {lives}\n"));
    }
    out.push_str("\n## Capabilities\n\n");
    out.push_str(&format!(
        "- committed actions: {}\n- life amounts: {}\n- snapshots: {}\n- targets: {}\n- full zone changes: {}\n",
        canon.capabilities.has_committed_actions,
        canon.capabilities.has_life_amounts,
        canon.capabilities.has_snapshots,
        canon.capabilities.has_targets,
        canon.capabilities.has_full_zone_changes
    ));
    out.push_str("\n## Stats\n\n");
    out.push_str(&format!(
        "- public events: {}\n- seat events: {}\n- thoughts: {}\n- hidden draws: {}\n- messages: {}\n",
        canon.stats.public_events, canon.stats.seat_events, canon.stats.thoughts, canon.stats.hidden_draws, canon.stats.messages
    ));

    out.push_str("\n## Seats\n\n");
    for seat in &canon.seats {
        out.push_str(&format!(
            "- Seat {}: {} — {} (commander: {}){}\n",
            seat.seat,
            seat.player_name,
            seat.deck_name,
            seat.commander,
            seat.personality
                .as_deref()
                .map(|personality| format!(" — personality: {personality}"))
                .unwrap_or_default()
        ));
    }

    let message_map = canon
        .messages
        .iter()
        .map(|message| (message.message_id, message))
        .collect::<HashMap<_, _>>();

    let mut current_round: Option<u32> = None;
    for beat in &canon.beats {
        if current_round != Some(beat.round) {
            out.push_str(&format!("\n## Round {}\n", beat.round));
            current_round = Some(beat.round);
        }
        out.push_str(&format!(
            "\n### {} — {} (seq {}–{}, significance {})\n\n",
            beat.title,
            beat_kind_label(beat.kind),
            beat.seq_start,
            beat.seq_end,
            beat.significance
        ));
        out.push_str(&format!(
            "- Kind: `{:?}`; visibility: `{:?}`; actors: {:?}; cards: {}\n",
            beat.kind,
            beat.visibility,
            beat.actors,
            if beat.cards.is_empty() {
                "none".to_owned()
            } else {
                beat.cards.join(", ")
            }
        ));
        out.push_str(&format!("- Summary: {}\n", beat.summary));
        for fact in &beat.facts {
            let channel = fact
                .channel
                .map(|channel| format!(", channel: {:?}", channel))
                .unwrap_or_default();
            let evidence = if fact.evidence.is_empty() {
                "no evidence".to_owned()
            } else {
                fact.evidence.join(", ")
            };
            out.push_str(&format!(
                "- Fact `{}` [{:?}{}]: {} — evidence: {}\n",
                fact.id, fact.class, channel, fact.statement, evidence
            ));
        }
        for message_id in &beat.message_ids {
            if let Some(message) = message_map.get(message_id) {
                let timestamp = message.timestamp.as_deref().unwrap_or("time unknown");
                out.push_str(&format!(
                    "- Quote #{} ({} / seat {} at {}): {}\n",
                    message.message_id, message.player_name, message.seat, timestamp, message.text
                ));
            }
        }
    }
    out
}

fn beat_kind_label(kind: BeatKind) -> &'static str {
    match kind {
        BeatKind::Opening => "Opening",
        BeatKind::Spell => "Spell",
        BeatKind::Combat => "Combat",
        BeatKind::Elimination => "Elimination",
        BeatKind::Talk => "Talk",
        BeatKind::Setup => "Setup",
        BeatKind::Background => "Background",
        BeatKind::Other => "Other",
    }
}

fn seat_lookup(seats: &[SeatInfo], seat: usize) -> String {
    seats
        .iter()
        .find(|info| info.seat == seat)
        .map(|info| info.player_name.clone())
        .unwrap_or_else(|| format!("Seat {seat}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/history/game-warlord-broker-sentinel-instigator")
    }

    fn load(directors_cut: bool) -> CanonLedger { load_archive_canon(&archive_dir(), &CanonOptions { directors_cut }).unwrap() }

    fn spell_beat<'a>(canon: &'a CanonLedger, card: &str, seq: u64) -> &'a Beat {
        canon
            .beats
            .iter()
            .find(|beat| {
                beat.kind == BeatKind::Spell
                    && beat.cards.iter().any(|name| name == card)
                    && beat.seq_start <= seq
                    && beat.seq_end >= seq
            })
            .unwrap_or_else(|| panic!("missing spell beat for {card} at {seq}"))
    }

    fn beat_has_evidence(beat: &Beat, evidence: &str) -> bool {
        beat.facts
            .iter()
            .any(|fact| fact.evidence.iter().any(|entry| entry == evidence))
    }

    fn seat(seat: usize, player_name: &str, commander: &str) -> SeatInfo {
        SeatInfo {
            seat,
            player_name: player_name.to_owned(),
            deck_name: "Test deck".to_owned(),
            commander: commander.to_owned(),
            personality: None,
        }
    }

    fn archive_with_events(events: Vec<GameEvent>) -> ArchiveData {
        ArchiveData {
            game_id: "test-game".to_owned(),
            title: "Alpha vs Beta — Commander".to_owned(),
            winner: None,
            final_lives: Vec::new(),
            seats: vec![seat(0, "Alpha", "Alpha Commander"), seat(1, "Beta", "Beta Commander")],
            commander_cards: HashSet::new(),
            max_round: 2,
            final_battlefield: HashSet::new(),
            capabilities: SourceCapabilities::default(),
            stats: CanonStats::default(),
            public_events: events,
            thoughts: Vec::new(),
            hidden_draws: Vec::new(),
            messages: Vec::new(),
        }
    }

    #[test]
    fn opening_summary_uses_actual_seat_count() {
        let canon = load(false);
        let opening = canon
            .beats
            .iter()
            .find(|beat| beat.kind == BeatKind::Opening)
            .unwrap_or_else(|| panic!("missing opening beat"));
        assert_eq!(
            opening.summary,
            format!(
                "The {}-seat Commander table opens with commanders and greetings.",
                canon.seats.len()
            )
        );
    }

    #[test]
    fn unattributed_cast_does_not_blame_seat_zero() {
        let cast = GameEvent {
            seq: 10,
            time_secs: 0,
            round: 1,
            turn: 2,
            phase: Some("first main phase".to_owned()),
            kind: "SpellCast".to_owned(),
            actor: None,
            object: Some("Wrath of Test".to_owned()),
            source: None,
        };
        let destroy = GameEvent {
            seq: 11,
            time_secs: 1,
            round: 1,
            turn: 2,
            phase: Some("first main phase".to_owned()),
            kind: "Destroy".to_owned(),
            actor: None,
            object: Some("Beta's Bear".to_owned()),
            source: Some("Wrath of Test".to_owned()),
        };
        let sacrifice = GameEvent {
            seq: 12,
            time_secs: 2,
            round: 1,
            turn: 2,
            phase: Some("first main phase".to_owned()),
            kind: "Sacrifice".to_owned(),
            actor: None,
            object: Some("Beta's Bird".to_owned()),
            source: Some("Wrath of Test".to_owned()),
        };
        let data = archive_with_events(vec![cast.clone(), destroy, sacrifice]);
        let mut used = BTreeSet::new();
        let beat = build_spell_beat(&data, &cast, &mut used);

        assert!(beat.actors.is_empty());
        assert_eq!(beat.title, "Unattributed cast: Wrath of Test");
        assert!(beat.summary.starts_with("An unattributed source casts Wrath of Test"));
        for fact in &beat.facts {
            assert!(!fact.statement.contains("Alpha"));
        }
        assert!(
            beat.facts
                .iter()
                .any(|fact| fact.statement == "An unattributed source casts Wrath of Test in round 1, turn 2.")
        );
        assert!(
            beat.facts
                .iter()
                .any(|fact| fact.statement == "Beta's Bear is destroyed by Wrath of Test (owner unknown).")
        );
        assert!(
            beat.facts
                .iter()
                .any(|fact| fact.statement == "Beta's Bird is sacrificed (source: Wrath of Test; owner unknown).")
        );
    }

    #[test]
    fn table_cut_captures_the_spine_and_public_messages() {
        let canon = load(false);
        assert_eq!(canon.cut, CutMode::Table);
        assert_eq!(canon.winner, Some(1));
        assert_eq!(
            canon
                .final_lives
                .iter()
                .map(|entry| (entry.seat, entry.life))
                .collect::<Vec<_>>(),
            vec![(0, -7), (1, 51), (2, -95), (3, -1)]
        );
        assert_eq!(canon.stats.messages, 318);
        assert_eq!(canon.stats.thoughts, 258);
        assert_eq!(canon.stats.hidden_draws, 28);
        assert!(canon.capabilities.has_targets);
        assert!(!canon.capabilities.has_life_amounts);

        let message = |id: u64| {
            canon
                .messages
                .iter()
                .find(|message| message.message_id == id)
                .unwrap_or_else(|| panic!("missing message {id}"))
        };
        assert_eq!(message(1).phase, None);
        assert!(message(76).text.contains("fireplace"));
        assert!(message(253).text.contains("receivables"));
        assert!(message(316).text.contains("fair notice"));

        let sundering = spell_beat(&canon, "Sundering Eruption", 371);
        assert!(sundering.seq_start <= 353);
        assert!(beat_has_evidence(sundering, "event:353"));
        assert!(beat_has_evidence(sundering, "event:371"));
        assert!(beat_has_evidence(sundering, "event:382"));

        assert!(spell_beat(&canon, "Kaalia of the Vast", 420).seq_end >= 420);
        assert!(spell_beat(&canon, "Kaalia of the Vast", 1676).seq_end >= 1676);

        let blasph = spell_beat(&canon, "Blasphemous Act", 649);
        assert!(beat_has_evidence(blasph, "event:649"));
        assert!(beat_has_evidence(blasph, "event:661"));
        assert!(blasph.message_ids.contains(&76));

        assert!(beat_has_evidence(
            spell_beat(&canon, "Valgavoth, Harrower of Souls", 930),
            "event:930"
        ));
        assert!(beat_has_evidence(
            spell_beat(&canon, "Shilgengar, Sire of Famine", 1392),
            "event:1392"
        ));
        assert!(beat_has_evidence(spell_beat(&canon, "Underworld Dreams", 1586), "event:1586"));

        let vona = spell_beat(&canon, "Vona's Hunger", 1707);
        assert!(beat_has_evidence(vona, "event:1721"));
        assert!(vona.message_ids.contains(&159));

        assert!(beat_has_evidence(
            spell_beat(&canon, "Angelic Sell-Sword", 2294),
            "event:2294"
        ));
        assert!(beat_has_evidence(spell_beat(&canon, "Fiend Hunter", 2779), "event:2779"));
        let emissary = spell_beat(&canon, "Serra's Emissary", 2994);
        assert!(beat_has_evidence(emissary, "event:2994"));
        assert!(beat_has_evidence(emissary, "event:2999"));

        let eliminations = canon
            .beats
            .iter()
            .filter(|beat| beat.kind == BeatKind::Elimination)
            .collect::<Vec<_>>();
        assert_eq!(eliminations.len(), 3);
        for (seq, seat) in [(1905, 0), (2730, 3), (3132, 2)] {
            let beat = eliminations
                .iter()
                .find(|beat| beat.seq_start == seq)
                .unwrap_or_else(|| panic!("missing elimination {seq}"));
            assert_eq!(beat.actors, vec![seat]);
            assert!(beat.significance >= 100);
            assert!(beat_has_evidence(beat, &format!("event:{seq}")));
        }
        assert!(
            eliminations
                .iter()
                .find(|beat| beat.seq_start == 1905)
                .unwrap()
                .message_ids
                .contains(&253)
        );
        let instigator_loss = eliminations.iter().find(|beat| beat.seq_start == 2730).unwrap();
        assert!(instigator_loss.message_ids.contains(&316));
        assert!(instigator_loss.message_ids.contains(&317));
        assert!(instigator_loss.message_ids.contains(&318));

        for beat in &canon.beats {
            assert_eq!(beat.visibility, VisibilityChannel::Public);
            for fact in &beat.facts {
                assert_ne!(fact.class, FactClass::Reported);
                assert_eq!(fact.channel, None);
                if fact.class == FactClass::Observed || fact.class == FactClass::Derived {
                    assert!(!fact.evidence.is_empty());
                }
                assert!(!fact.evidence.iter().any(|entry| entry.starts_with("private_thought:")));
            }
        }

        let markdown = canon_markdown(&canon);
        assert!(markdown.contains("Blasphemous Act"));
        assert!(markdown.contains("Round 4"));
        assert!(markdown.contains("Final lives"));
    }

    #[test]
    fn directors_cut_adds_private_commentary_without_leaking_to_public_visibility() {
        let table = load(false);
        let directors = load(true);
        assert_eq!(directors.cut, CutMode::DirectorsCut);
        assert_eq!(directors.stats, table.stats);

        let private_facts = directors
            .beats
            .iter()
            .flat_map(|beat| beat.facts.iter().map(move |fact| (beat, fact)))
            .filter(|(_, fact)| fact.class == FactClass::Reported && fact.channel == Some(VisibilityChannel::PrivateCommentary))
            .collect::<Vec<_>>();
        assert!(!private_facts.is_empty());
        assert!(
            private_facts
                .iter()
                .any(|(_, fact)| fact.evidence.iter().any(|entry| entry.starts_with("private_thought:seat")))
        );
        assert!(private_facts.iter().any(|(_, fact)| fact.statement.contains("hidden draw")));
        for beat in &directors.beats {
            assert_eq!(beat.visibility, VisibilityChannel::Public);
            let private_count = beat
                .facts
                .iter()
                .filter(|fact| fact.channel == Some(VisibilityChannel::PrivateCommentary))
                .count();
            assert!(private_count <= 2);
        }
        let blasph = spell_beat(&directors, "Blasphemous Act", 649);
        assert!(
            blasph
                .facts
                .iter()
                .any(|fact| fact.channel == Some(VisibilityChannel::PrivateCommentary)
                    && fact.evidence.iter().any(|entry| entry.starts_with("private_thought:seat3:T")))
        );
        assert_eq!(load(false), table);
    }
}
