//! Engine-only benchmark: plays a 2-4 seat game on Ironsmith with a simple scripted player.
//!
//! cargo run --release --example bench_game -- <cards.json> <max_decisions> <seed> <deck1.txt> <deck2.txt> [...]
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use agent_knights_core::{
    GameActionChoices, GameActionPayload, ManaPaymentAction, ManaPaymentInput, PendingGameAction, PriorityPromptPolicy,
    ProliferateInput, SeatId, TargetInput, TextRule,
};
use agent_knights_mtg::{CardCatalog, EngineDriver, EngineEvent, EngineSetup, IronsmithEngine, PreparedSeat, validate_deck_text};

fn reply(action: &PendingGameAction, blocked: &std::collections::HashSet<String>) -> GameActionPayload {
    match &action.choices {
        GameActionChoices::Priority { actions } => {
            let pick = ["keep_opening_hand", "play_land", "cast_spell", "pass_priority"]
                .iter()
                .find_map(|kind| {
                    actions
                        .iter()
                        .find(|action| action.kind == *kind && !blocked.contains(&action.label))
                })
                .or_else(|| actions.first());
            GameActionPayload::Priority {
                action_index: pick.map(|action| action.index).unwrap_or(0),
            }
        }
        GameActionChoices::Boolean { .. } => GameActionPayload::Boolean(true),
        GameActionChoices::Number {
            min, max, is_x_value, ..
        } => GameActionPayload::Number(if *is_x_value { *max } else { *min }),
        GameActionChoices::Text { initial_value, rule, .. } => GameActionPayload::Text(match rule {
            TextRule::Any => initial_value.clone().unwrap_or_default(),
            TextRule::KnownNames(names) => initial_value
                .clone()
                .filter(|value| rule.allows(value))
                .or_else(|| names.first().cloned())
                .unwrap_or_default(),
        }),
        GameActionChoices::Objects {
            candidates, min, max, ..
        } => GameActionPayload::Objects(
            candidates
                .iter()
                .filter(|candidate| candidate.legal)
                .take((*min).max(max.unwrap_or(1).min(1)))
                .map(|candidate| candidate.object_id)
                .collect(),
        ),
        GameActionChoices::Options { options, min, .. } => GameActionPayload::Options(
            options
                .iter()
                .filter(|option| option.legal)
                .take((*min).max(1))
                .map(|option| option.index)
                .collect(),
        ),
        GameActionChoices::Order { items, .. } => GameActionPayload::Objects(items.iter().map(|item| item.object_id).collect()),
        GameActionChoices::Attackers { .. } => GameActionPayload::Attackers(Vec::new()),
        GameActionChoices::Blockers { .. } => GameActionPayload::Blockers(Vec::new()),
        GameActionChoices::Distribution { .. } => GameActionPayload::Distribution(Vec::new()),
        GameActionChoices::Colors {
            available_colors, count, ..
        } => GameActionPayload::Colors(vec![available_colors.first().cloned().unwrap_or_default(); *count as usize]),
        GameActionChoices::Counters { .. } => GameActionPayload::Counters(Vec::new()),
        GameActionChoices::Partition { .. } => GameActionPayload::Partition(Vec::new()),
        GameActionChoices::Proliferate { .. } => GameActionPayload::Proliferate(ProliferateInput {
            permanents: Vec::new(),
            players: Vec::new(),
        }),
        GameActionChoices::Targets { requirements, .. } => GameActionPayload::Targets(
            requirements
                .iter()
                .flat_map(|requirement| requirement.legal_targets.iter().take(requirement.min_targets.max(1)).cloned())
                .map(|target| match target {
                    agent_knights_core::TargetView::Player { seat, .. } => TargetInput::Player { seat },
                    agent_knights_core::TargetView::Object { object_id, .. } => TargetInput::Object { object_id },
                })
                .collect(),
        ),
        GameActionChoices::ManaPayment { .. } => GameActionPayload::ManaPayment(ManaPaymentInput {
            action: ManaPaymentAction::Auto,
            source: None,
            ability_index: None,
        }),
    }
}

fn fallback(action: &PendingGameAction) -> GameActionPayload {
    match &action.choices {
        GameActionChoices::Priority { actions } => GameActionPayload::Priority {
            action_index: actions
                .iter()
                .find(|action| action.kind == "pass_priority")
                .or_else(|| actions.first())
                .map(|action| action.index)
                .unwrap_or(0),
        },
        GameActionChoices::ManaPayment { .. } => GameActionPayload::ManaPayment(ManaPaymentInput {
            action: ManaPaymentAction::Cancel,
            source: None,
            ability_index: None,
        }),
        _ => reply(action, &std::collections::HashSet::new()),
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let catalog = Arc::new(CardCatalog::new(&args[1]));
    let max_decisions: usize = args[2].parse().unwrap();
    let seed: u64 = args[3].parse().unwrap();
    let started = Instant::now();
    let seats: Vec<PreparedSeat> = args[4..]
        .iter()
        .enumerate()
        .map(|(index, path)| PreparedSeat {
            seat: SeatId::from_index(index),
            player_name: format!("P{index}"),
            deck: validate_deck_text(&catalog, &std::fs::read_to_string(path).unwrap(), format!("P{index}"), None).unwrap(),
        })
        .collect();
    eprintln!("decks ready in {:.1}s", started.elapsed().as_secs_f64());
    let setup = EngineSetup {
        seats,
        seed,
        max_turns: 200,
        // New games use the current policy; set AGENT_KNIGHTS_BENCH_LEGACY_PROMPTS to ask on every window.
        priority_prompt_policy: if std::env::var_os("AGENT_KNIGHTS_BENCH_LEGACY_PROMPTS").is_some() {
            PriorityPromptPolicy::Legacy
        } else {
            PriorityPromptPolicy::CURRENT
        },
        lazy_priority_seats: Vec::new(),
    };
    let mut session = IronsmithEngine::new(catalog).spawn(setup).unwrap();
    let started = Instant::now();
    let mut since = Instant::now();
    let (mut decisions, mut turns) = (0usize, 0u32);
    let mut gaps: Vec<Duration> = Vec::new();
    // Bounded menus may offer an unpayable cast; skip one whose payment was cancelled until the turn ends.
    let mut blocked = std::collections::HashSet::new();
    let mut last_label: Option<String> = None;
    // Fingerprint of every menu offered and every reply: equal across builds means the same game.
    let mut trace = std::collections::hash_map::DefaultHasher::new();
    loop {
        match session.next_event().await {
            Some(EngineEvent::Decision(request)) => {
                gaps.push(since.elapsed());
                decisions += 1;
                if since.elapsed() > Duration::from_secs(1) {
                    let kind = format!("{:?}", request.action.choices)
                        .chars()
                        .take_while(|c| c.is_alphanumeric())
                        .collect::<String>();
                    eprintln!(
                        "SLOW #{decisions} turn={turns} {:.1}s after {:?} -> seat {:?} {kind}: {:?}",
                        since.elapsed().as_secs_f64(),
                        last_label,
                        request.action.seat,
                        request.action.prompt(),
                    );
                }
                let payload = reply(&request.action, &blocked);
                if std::env::var_os("BENCH_DUMP").is_some() {
                    eprintln!(
                        "D{decisions} turn={turns} seat={:?} {:?} -> {:?}",
                        request.action.seat, request.action.choices, payload
                    );
                }
                {
                    use std::hash::{Hash, Hasher};
                    format!("{:?}|{:?}|{:?}", request.action.seat, request.action.choices, payload).hash(&mut trace);
                    let _ = trace.finish();
                }
                if let (GameActionChoices::ManaPayment { payable: false, .. }, Some(label)) =
                    (&request.action.choices, &last_label)
                {
                    blocked.insert(label.clone());
                }
                last_label = match (&request.action.choices, &payload) {
                    (GameActionChoices::Priority { actions }, GameActionPayload::Priority { action_index }) => actions
                        .iter()
                        .find(|action| action.index == *action_index)
                        .map(|action| action.label.clone()),
                    _ => last_label.take(),
                };
                let accepted = match request.action.parse_submission(payload) {
                    Ok(accepted) => accepted,
                    Err(_) => request
                        .action
                        .parse_submission(fallback(&request.action))
                        .expect("fallback reply"),
                };
                let _ = request.responder.send(accepted);
                since = Instant::now();
                if decisions >= max_decisions {
                    break;
                }
            }
            Some(EngineEvent::TurnCompleted { turn, .. }) => {
                turns = turn;
                blocked.clear();
            }
            Some(
                EngineEvent::Events { .. }
                | EngineEvent::ReplayProgress { .. }
                | EngineEvent::ReplaySnapshot { .. },
            ) => {}
            Some(EngineEvent::Finished { outcome, .. }) => {
                eprintln!("finished: {outcome:?}");
                break;
            }
            Some(EngineEvent::Failed { error }) => panic!("engine failed: {error}"),
            Some(EngineEvent::ReplayFailed { error }) => panic!("{error}"),
            None => break,
        }
    }
    let total = started.elapsed();
    gaps.sort();
    let pct = |p: f64| gaps[((gaps.len() as f64 - 1.0) * p) as usize].as_secs_f64() * 1000.0;
    println!(
        "trace={:016x} decisions={decisions} turns={turns} total={:.2}s per_decision_mean={:.1}ms p50={:.1}ms p90={:.1}ms max={:.1}ms",
        std::hash::Hasher::finish(&trace),
        total.as_secs_f64(),
        total.as_secs_f64() * 1000.0 / decisions.max(1) as f64,
        pct(0.5),
        pct(0.9),
        pct(1.0)
    );
    session.shutdown();
}
