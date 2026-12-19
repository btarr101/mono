use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
    time::Instant,
};

use anyhow::{Result, anyhow, bail};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::{
    card_catalog::CardCatalog,
    deck::DeckSnapshot,
    diagnostics::Diagnostics,
    game::{GameOutcome, GameSetup, GameSummary, PlayerSummary, prepare_shared_commander_game, run_prepared_game},
    store::{GameRow, SimulationRow, SimulationStore, StoredGame},
};

pub const DEFAULT_GAMES: u32 = 1;
pub const DEFAULT_SEED: u64 = 1;
pub const DEFAULT_MAX_TURNS: u32 = 120;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimulationConfig {
    pub decks: Vec<DeckSnapshot>,
    #[serde(default = "default_games")]
    pub games: u32,
    #[serde(default = "default_seed")]
    pub base_seed: u64,
    #[serde(default = "default_max_turns")]
    pub max_turns: u32,
    #[serde(default)]
    pub player_names: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SimulationProgress {
    pub total: u32,
    pub finished: u32,
    pub completed: u32,
    pub aborted: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct SeatSummary {
    pub seat: usize,
    pub deck_name: String,
    pub commander: Vec<String>,
    pub source: Option<String>,
    pub games: u32,
    pub wins: u32,
    pub aborted: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct SimulationSummary {
    pub games: u32,
    pub completed: u32,
    pub aborted: u32,
    pub average_turns: Option<f64>,
    pub seats: Vec<SeatSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct GameListItem {
    pub id: String,
    pub game_index: u32,
    pub seed: u64,
    pub status: String,
    pub winner_seat: Option<usize>,
    pub turns: u32,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SimulationView {
    pub id: String,
    pub status: String,
    pub error: Option<String>,
    pub base_seed: u64,
    pub max_turns: u32,
    pub player_names: Vec<String>,
    pub progress: SimulationProgress,
    pub summary: SimulationSummary,
    pub games: Vec<GameListItem>,
}

#[derive(Clone)]
pub struct SimulationDriver {
    sender: mpsc::UnboundedSender<String>,
}

impl SimulationDriver {
    pub fn start(store: Arc<dyn SimulationStore>, catalog: Arc<RwLock<CardCatalog>>, diagnostics: Diagnostics) -> Self {
        let (sender, mut receiver) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            match store.simulations_to_resume().await {
                Ok(ids) => {
                    for id in ids {
                        process_simulation(store.as_ref(), &catalog, &diagnostics, &id).await;
                    }
                }
                Err(error) => eprintln!("failed to load resumable simulations: {error}"),
            }
            while let Some(id) = receiver.recv().await {
                process_simulation(store.as_ref(), &catalog, &diagnostics, &id).await;
            }
        });
        Self { sender }
    }

    pub fn enqueue(&self, simulation_id: String) -> Result<()> {
        self.sender
            .send(simulation_id)
            .map_err(|_| anyhow!("simulation driver stopped"))
    }
}

impl SimulationConfig {
    pub fn validate(&self) -> Result<()> {
        if !(2..=4).contains(&self.decks.len()) {
            bail!("simulation needs 2 to 4 decks");
        }
        if self.games == 0 {
            bail!("simulation needs at least one game");
        }
        if self.max_turns == 0 {
            bail!("max_turns must be positive");
        }
        if let Some(names) = &self.player_names {
            if names.len() != self.decks.len() {
                bail!("player_names must match decks length");
            }
        }
        Ok(())
    }

    pub fn resolved_player_names(&self) -> Vec<String> {
        self.player_names
            .clone()
            .unwrap_or_else(|| (0..self.decks.len()).map(|seat| format!("Seat {}", seat + 1)).collect())
    }
}

pub fn build_simulation_view(row: &SimulationRow, games: &[GameRow]) -> Result<SimulationView> {
    let config: SimulationConfig = serde_json::from_str(&row.config_json)?;
    let mut completed = 0u32;
    let mut aborted = 0u32;
    let mut total_turns = 0u64;
    let mut seat_wins = vec![0u32; config.decks.len()];
    let mut seat_aborted = vec![0u32; config.decks.len()];
    let mut seat_games = vec![0u32; config.decks.len()];
    let mut game_items = Vec::with_capacity(games.len());

    for game in games {
        let summary: GameSummary = serde_json::from_str(&game.summary_json)?;
        let is_completed = summary.status == "completed";
        if is_completed {
            completed += 1;
            total_turns += summary.turns as u64;
        } else {
            aborted += 1;
        }
        for seat in 0..config.decks.len() {
            seat_games[seat] += 1;
            if !is_completed {
                seat_aborted[seat] += 1;
            }
            if summary.winner_seat == Some(seat) {
                seat_wins[seat] += 1;
            }
        }
        game_items.push(GameListItem {
            id: game.id.clone(),
            game_index: game.game_index,
            seed: game.seed,
            status: summary.status,
            winner_seat: summary.winner_seat,
            turns: summary.turns,
            reason: summary.reason,
        });
    }

    let seats = config
        .decks
        .iter()
        .enumerate()
        .map(|(seat, deck)| SeatSummary {
            seat,
            deck_name: deck.name.clone(),
            commander: deck.commander.iter().map(|entry| entry.name.clone()).collect(),
            source: deck.source.clone(),
            games: seat_games[seat],
            wins: seat_wins[seat],
            aborted: seat_aborted[seat],
        })
        .collect();
    let total_games = config.games;

    Ok(SimulationView {
        id: row.id.clone(),
        status: row.status.clone(),
        error: row.error.clone(),
        base_seed: config.base_seed,
        max_turns: config.max_turns,
        player_names: config.resolved_player_names(),
        progress: SimulationProgress {
            total: total_games,
            finished: games.len() as u32,
            completed,
            aborted,
        },
        summary: SimulationSummary {
            games: games.len() as u32,
            completed,
            aborted,
            average_turns: (completed > 0).then(|| total_turns as f64 / completed as f64),
            seats,
        },
        games: game_items,
    })
}

async fn process_simulation(
    store: &dyn SimulationStore,
    catalog: &Arc<RwLock<CardCatalog>>,
    diagnostics: &Diagnostics,
    simulation_id: &str,
) {
    let Some(row) = store.get_simulation(simulation_id).await.ok().flatten() else {
        return;
    };
    if row.status != "pending" && row.status != "running" {
        return;
    }

    if let Err(error) = run_simulation(store, catalog, diagnostics, &row).await {
        diagnostics.log(format!("sim={} failed: {error}", row.id));
        let _ = store
            .update_simulation_status(simulation_id, "failed", Some(&error.to_string()))
            .await;
    }
}

async fn run_simulation(
    store: &dyn SimulationStore,
    catalog: &Arc<RwLock<CardCatalog>>,
    diagnostics: &Diagnostics,
    row: &SimulationRow,
) -> Result<()> {
    let config: SimulationConfig = serde_json::from_str(&row.config_json)?;
    config.validate()?;
    store.update_simulation_status(&row.id, "running", None).await?;
    diagnostics.log(format!(
        "sim={} run games={} max_turns={} base_seed={}",
        row.id, config.games, config.max_turns, config.base_seed
    ));

    let player_names = config.resolved_player_names();

    for game_index in 0..config.games {
        if store.game_exists(&row.id, game_index).await? {
            continue;
        }

        let seed = derive_seed(config.base_seed, game_index);
        let setup = GameSetup {
            player_names: player_names.clone(),
            decks: config.decks.clone(),
            seed,
            max_turns: config.max_turns,
        };
        let label = format!("sim={} game={}", row.id, game_index);
        diagnostics.log(format!("{label} starting seed={seed}"));
        let outcome = run_game_blocking(catalog, setup, &player_names, &label, diagnostics).await;
        diagnostics.log(format!(
            "{label} finished status={} winner={:?} turns={} reason={:?}",
            outcome.summary.status, outcome.summary.winner_seat, outcome.summary.turns, outcome.summary.reason
        ));

        let stored = StoredGame {
            id: format!("{}:{}", row.id, game_index),
            simulation_id: row.id.clone(),
            game_index,
            seed,
            summary: outcome.summary,
            log_json: serde_json::to_string(&outcome.log)?,
        };
        store.insert_game(&stored).await?;
    }

    store.update_simulation_status(&row.id, "completed", None).await?;
    diagnostics.log(format!("sim={} completed", row.id));
    Ok(())
}

async fn run_game_blocking(
    catalog: &Arc<RwLock<CardCatalog>>,
    setup: GameSetup,
    player_names: &[String],
    label: &str,
    diagnostics: &Diagnostics,
) -> GameOutcome {
    let catalog = catalog.clone();
    let names = player_names.to_vec();
    let label = label.to_string();
    let diagnostics = diagnostics.clone();
    match tokio::task::spawn_blocking(move || {
        let started = Instant::now();
        match catch_unwind(AssertUnwindSafe(|| {
            let game = prepare_shared_commander_game(&catalog, &setup)?;
            diagnostics.log(format!(
                "{label} setup in {}ms (seed={})",
                started.elapsed().as_millis(),
                setup.seed
            ));
            run_prepared_game(game, &setup, Some((&label, &diagnostics)))
        })) {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(error)) => GameOutcome {
                summary: aborted_summary(&names, error),
                log: Vec::new(),
            },
            Err(payload) => GameOutcome {
                summary: aborted_summary(&names, format!("game panicked: {}", panic_payload(payload))),
                log: Vec::new(),
            },
        }
    })
    .await
    {
        Ok(outcome) => outcome,
        Err(error) => GameOutcome {
            summary: aborted_summary(player_names, format!("game task failed: {error}")),
            log: Vec::new(),
        },
    }
}

fn derive_seed(base: u64, index: u32) -> u64 {
    let mut value = base ^ (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

fn aborted_summary(player_names: &[String], reason: String) -> GameSummary {
    let players = player_names
        .iter()
        .enumerate()
        .map(|(seat, name)| PlayerSummary {
            seat,
            name: name.clone(),
            life: 40,
            commander_casts: 0,
        })
        .collect();
    GameSummary {
        status: "aborted".to_string(),
        winner_seat: None,
        winner_name: None,
        turns: 0,
        reason: Some(reason),
        players,
        events: 0,
    }
}

fn panic_payload(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        return (*message).to_string();
    }
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }
    "unknown panic payload".to_string()
}

fn default_games() -> u32 { DEFAULT_GAMES }

fn default_seed() -> u64 { DEFAULT_SEED }

fn default_max_turns() -> u32 { DEFAULT_MAX_TURNS }
