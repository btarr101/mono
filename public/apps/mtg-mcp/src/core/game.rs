use std::time::Instant;

use ironsmith::{
    ExecutionProgress, GameResult,
    engine::prelude::{CombatState, GameState, PlayerId, TriggerQueue, Zone, execute_turn_with},
};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

use super::{card_catalog::CardCatalog, deck::DeckSnapshot, diagnostics::Diagnostics, policy::BasicCommanderPolicy};

#[derive(Clone, Debug)]
pub struct GameSetup {
    pub player_names: Vec<String>,
    pub decks: Vec<DeckSnapshot>,
    pub seed: u64,
    pub max_turns: u32,
}

impl GameSetup {
    pub fn resolved_player_names(&self) -> Vec<String> {
        if self.player_names.len() == self.decks.len() {
            self.player_names.clone()
        } else {
            (0..self.decks.len()).map(|seat| format!("Seat {}", seat + 1)).collect()
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogEvent {
    pub turn: u32,
    pub kind: String,
    pub player: Option<usize>,
    pub object: Option<String>,
    pub source: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayerSummary {
    pub seat: usize,
    pub name: String,
    pub life: i32,
    pub commander_casts: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameSummary {
    pub status: String,
    pub winner_seat: Option<usize>,
    pub winner_name: Option<String>,
    pub turns: u32,
    pub reason: Option<String>,
    pub players: Vec<PlayerSummary>,
    pub events: u32,
}

#[derive(Clone, Debug)]
pub struct GameOutcome {
    pub summary: GameSummary,
    pub log: Vec<LogEvent>,
}

pub fn ensure_game_cards(catalog: &mut CardCatalog, setup: &GameSetup) -> Result<(), String> {
    let all_names: Vec<&str> = setup
        .decks
        .iter()
        .flat_map(|deck| {
            deck.commander_names()
                .chain(deck.mainboard.iter().map(|entry| entry.name.as_str()))
        })
        .collect();
    catalog.ensure_cards(all_names).map_err(|error| error.to_string())
}

pub fn build_commander_game(catalog: &CardCatalog, setup: &GameSetup) -> Result<GameState, String> {
    let player_names = setup.resolved_player_names();
    let mut game = GameState::new(player_names, 40);
    game.set_random_seed(setup.seed);
    game.set_commander_damage_loss_enabled(true);
    game.set_commander_damage_loss_threshold(21);

    for (seat, deck) in setup.decks.iter().enumerate() {
        let player = PlayerId::from_index(seat as u8);
        for commander in deck.expanded_commanders() {
            let definition = catalog
                .get(&commander)
                .ok_or_else(|| format!("missing commander definition: {commander}"))?;
            let object = game.create_object_from_catalog_definition(definition, catalog.registry(), player, Zone::Command);
            game.set_as_commander(object, player);
        }
        for card in deck.expanded_mainboard() {
            let definition = catalog.get(&card).ok_or_else(|| format!("missing card definition: {card}"))?;
            game.create_object_from_catalog_definition(definition, catalog.registry(), player, Zone::Library);
        }
    }

    for seat in 0..setup.decks.len() {
        let player = PlayerId::from_index(seat as u8);
        game.shuffle_player_library(player);
    }
    for seat in 0..setup.decks.len() {
        let player = PlayerId::from_index(seat as u8);
        game.draw_cards(player, 7);
    }

    Ok(game)
}

pub fn prepare_shared_commander_game(catalog: &RwLock<CardCatalog>, setup: &GameSetup) -> Result<GameState, String> {
    {
        let mut catalog = catalog.write();
        ensure_game_cards(&mut catalog, setup)?;
    }
    let catalog = catalog.read();
    build_commander_game(&catalog, setup)
}

pub fn setup_commander_game(catalog: &mut CardCatalog, setup: &GameSetup) -> Result<GameState, String> {
    ensure_game_cards(catalog, setup)?;
    build_commander_game(catalog, setup)
}

pub fn run_game(catalog: &mut CardCatalog, setup: &GameSetup) -> Result<GameOutcome, String> {
    let game = setup_commander_game(catalog, setup)?;
    run_prepared_game(game, setup, None)
}

pub fn run_prepared_game(
    mut game: GameState,
    setup: &GameSetup,
    trace: Option<(&str, &Diagnostics)>,
) -> Result<GameOutcome, String> {
    let started = Instant::now();
    let player_names = setup.resolved_player_names();

    let mut policy = match trace {
        Some((label, diagnostics)) => BasicCommanderPolicy::with_trace(label, diagnostics.clone()),
        None => BasicCommanderPolicy::new(),
    };
    let mut combat = CombatState::default();
    let mut trigger_queue = TriggerQueue::new();
    let mut events = Vec::new();
    let mut turns_played = 0;
    let max_turns = setup.max_turns.max(1);

    let result = loop {
        if turns_played >= max_turns {
            break Err(format!("turn limit reached ({max_turns})"));
        }
        turns_played += 1;
        let active_turn = game.turn.turn_number;
        if let Some((label, diagnostics)) = trace {
            diagnostics.log(format!(
                "{label} turn={active_turn} active={} begin",
                game.turn.active_player.index()
            ));
        }
        let turn_started = Instant::now();

        let outcome = execute_turn_with(&mut game, &mut combat, &mut trigger_queue, &mut policy);
        if let Some((label, diagnostics)) = trace {
            let outcome_label = match &outcome {
                Ok(ExecutionProgress::Complete(())) => "complete",
                Ok(ExecutionProgress::GameOver(_)) => "game_over",
                Ok(ExecutionProgress::Pending(_)) => "pending",
                Err(_) => "error",
            };
            diagnostics.log(format!(
                "{label} turn={active_turn} end={outcome_label} in {}ms events={}",
                turn_started.elapsed().as_millis(),
                game.turn_store.turn_history.event_records.len()
            ));
        }

        match outcome {
            Ok(ExecutionProgress::Complete(())) => {
                collect_turn_events(&game, active_turn, &mut events);
                game.next_turn();
            }
            Ok(ExecutionProgress::GameOver(result)) => {
                collect_turn_events(&game, active_turn, &mut events);
                break Ok(result);
            }
            Ok(ExecutionProgress::Pending(prompt)) => {
                collect_turn_events(&game, active_turn, &mut events);
                break Err(format!("unexpected pending decision: {prompt:?}"));
            }
            Err(error) => {
                collect_turn_events(&game, active_turn, &mut events);
                break Err(format!("engine error: {error}"));
            }
        }
    };

    let summary = summarize_game(&game, &player_names, turns_played, result, events.len() as u32);
    if let Some((label, diagnostics)) = trace {
        diagnostics.log(format!(
            "{label} result status={} winner={:?} turns={} reason={:?} elapsed={}ms",
            summary.status,
            summary.winner_seat,
            summary.turns,
            summary.reason,
            started.elapsed().as_millis()
        ));
    }
    Ok(GameOutcome { summary, log: events })
}

pub fn summarize_game(
    game: &GameState,
    player_names: &[String],
    turns_played: u32,
    result: Result<GameResult, String>,
    event_count: u32,
) -> GameSummary {
    let (status, winner_seat, winner_name, reason) = match result {
        Ok(GameResult::Winner(winner)) => {
            let seat = winner.index();
            (
                "completed".to_string(),
                Some(seat),
                game.player(winner).map(|player| player.name.clone()),
                None,
            )
        }
        Ok(GameResult::Remaining(players)) if players.len() == 1 => {
            let winner = players[0];
            let seat = winner.index();
            (
                "completed".to_string(),
                Some(seat),
                game.player(winner).map(|player| player.name.clone()),
                None,
            )
        }
        Ok(GameResult::Remaining(players)) => (
            "completed".to_string(),
            None,
            None,
            Some(format!("multiple players remaining: {}", players.len())),
        ),
        Ok(GameResult::Draw) => ("completed".to_string(), None, None, Some("draw".to_string())),
        Err(error) => ("aborted".to_string(), None, None, Some(error)),
    };

    let players = player_names
        .iter()
        .enumerate()
        .map(|(seat, name)| {
            let player = PlayerId::from_index(seat as u8);
            PlayerSummary {
                seat,
                name: name.clone(),
                life: game.player(player).map(|player| player.life).unwrap_or(0),
                commander_casts: game.commander_cast_count_for_player(player),
            }
        })
        .collect::<Vec<_>>();

    GameSummary {
        status,
        winner_seat,
        winner_name,
        turns: turns_played,
        reason,
        players,
        events: event_count,
    }
}

pub fn collect_turn_events(game: &GameState, turn: u32, events: &mut Vec<LogEvent>) {
    for record in game.turn_store.turn_history.event_records.iter() {
        let event = &record.event;
        let object = record
            .object_snapshot
            .as_ref()
            .map(|snapshot| snapshot.name.clone())
            .or_else(|| event.snapshot().map(|snapshot| snapshot.name.clone()));
        let source = record.source_snapshot.as_ref().map(|snapshot| snapshot.name.clone());
        let player = event
            .player()
            .or_else(|| record.object_snapshot.as_ref().map(|snapshot| snapshot.controller))
            .or_else(|| record.source_snapshot.as_ref().map(|snapshot| snapshot.controller))
            .map(|player| player.index());
        events.push(LogEvent {
            turn,
            kind: format!("{:?}", event.kind()),
            player,
            object,
            source,
        });
    }
}
