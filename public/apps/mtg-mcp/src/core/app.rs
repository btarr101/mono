use std::{path::PathBuf, sync::Arc};

use anyhow::{Context, Result, anyhow, bail};
use parking_lot::RwLock;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use super::{
    card_catalog::CardCatalog,
    config::Config,
    decision::PendingDecisionView,
    deck::{DeckSnapshot, DeckValidation, validate_deck_text},
    diagnostics::Diagnostics,
    game::{GameSummary, LogEvent},
    import::DeckImporter,
    interactive::{
        InteractiveGameRequest, InteractiveGameView, InteractiveGameViewResponse, InteractiveGames, InteractiveLogPage,
        ResumeGameJobView, SeatController,
    },
    simulation::{SimulationConfig, SimulationDriver, SimulationView, build_simulation_view},
    store::{SimulationStore, SqliteStore},
};

pub struct AppState {
    pub store: Arc<dyn SimulationStore>,
    pub catalog: Arc<RwLock<CardCatalog>>,
    driver: SimulationDriver,
    importer: DeckImporter,
    games: InteractiveGames,
    diagnostics_log_path: PathBuf,
}

pub struct SimulationRequest {
    pub decks: Vec<String>,
    pub deck_names: Option<Vec<String>>,
    pub games: u32,
    pub base_seed: u64,
    pub max_turns: u32,
    pub player_names: Option<Vec<String>>,
}

pub struct CreateGameRequest {
    pub decks: Vec<String>,
    pub deck_names: Option<Vec<String>>,
    pub player_names: Option<Vec<String>>,
    pub controllers: Option<Vec<SeatController>>,
    pub base_seed: u64,
    pub max_turns: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct DiagnosticsLogView {
    pub path: String,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct GameLogPage {
    pub game_id: String,
    pub simulation_id: String,
    pub game_index: u32,
    pub seed: u64,
    pub summary: GameSummary,
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub next_offset: Option<usize>,
    pub events: Vec<LogEvent>,
}

impl AppState {
    pub async fn from_env() -> Result<Arc<Self>> {
        let config = Config::from_env_with_dotenv().context("load mtg-mcp configuration")?;
        std::fs::create_dir_all(&config.mtg_mcp_data_dir)
            .with_context(|| format!("create data directory {}", config.mtg_mcp_data_dir.display()))?;

        let store: Arc<dyn SimulationStore> = Arc::new(SqliteStore::connect(&config.database_url()).await?);
        let diagnostics_log_path = config.mtg_mcp_data_dir.join("mtg-mcp.log");
        let diagnostics = Diagnostics::open(&diagnostics_log_path).unwrap_or_else(|error| {
            eprintln!("failed to open diagnostics log {}: {error}", diagnostics_log_path.display());
            Diagnostics::default()
        });
        let catalog = Arc::new(RwLock::new(
            CardCatalog::new(config.cards_json()).with_diagnostics(diagnostics.clone()),
        ));
        let importer = DeckImporter::new(&config.moxfield_user_agent)?;
        let games = InteractiveGames::new(catalog.clone()).with_store(store.clone());
        games.resume_games().await?;
        let driver = SimulationDriver::start(store.clone(), catalog.clone(), diagnostics);
        Ok(Arc::new(Self {
            store,
            catalog,
            driver,
            importer,
            games,
            diagnostics_log_path,
        }))
    }

    pub async fn validate_deck(&self, deck_input: &str) -> Result<DeckValidation> {
        let resolved = self.importer.resolve(deck_input, "Deck").await?;
        let mut catalog = self.catalog.write();
        Ok(validate_deck_text(&mut catalog, &resolved.text))
    }

    pub async fn start_simulation(&self, request: SimulationRequest) -> Result<SimulationView> {
        if let Some(names) = &request.player_names {
            if names.len() != request.decks.len() {
                bail!("player_names must match decks length");
            }
        }

        let decks = self.resolve_decks(&request.decks, request.deck_names.as_deref()).await?;
        let config = SimulationConfig {
            decks,
            games: request.games,
            base_seed: request.base_seed,
            max_turns: request.max_turns,
            player_names: request.player_names,
        };
        config.validate()?;

        let id = format!("sim_{}", Uuid::new_v4());
        let config_json = serde_json::to_string(&config)?;
        self.store.insert_simulation(&id, &config_json).await?;
        self.driver.enqueue(id.clone())?;
        self.get_simulation(&id)
            .await?
            .ok_or_else(|| anyhow!("simulation disappeared after insert"))
    }

    pub async fn create_game(&self, request: CreateGameRequest) -> Result<InteractiveGameView> {
        let CreateGameRequest {
            decks: deck_inputs,
            deck_names,
            player_names,
            controllers,
            base_seed,
            max_turns,
        } = request;
        if max_turns == 0 {
            bail!("max_turns must be positive");
        }
        let decks = self.resolve_decks(&deck_inputs, deck_names.as_deref()).await?;
        if let Some(names) = &player_names {
            if names.len() != decks.len() {
                bail!("player_names must match decks length");
            }
        }
        if let Some(controllers) = &controllers {
            if controllers.len() != decks.len() {
                bail!("controllers must match decks length");
            }
        }
        let player_names = player_names.unwrap_or_else(|| (0..decks.len()).map(|seat| format!("Seat {}", seat + 1)).collect());
        let controllers = controllers.unwrap_or_else(|| {
            (0..decks.len())
                .map(|seat| {
                    if seat == 0 {
                        SeatController::Human
                    } else {
                        SeatController::Policy
                    }
                })
                .collect()
        });

        self.games
            .create_game(InteractiveGameRequest {
                decks,
                player_names,
                controllers,
                seed: base_seed,
                max_turns,
            })
            .await
    }

    pub fn list_games(&self) -> Vec<InteractiveGameView> { self.games.list() }

    pub fn get_game(&self, id: &str) -> Result<InteractiveGameView> { Ok(self.games.get(id)?.update_view()) }

    pub fn get_game_view(&self, id: &str, seat: usize) -> Result<InteractiveGameViewResponse> {
        self.games.get(id)?.get_view(seat)
    }

    pub fn get_legal_actions(&self, id: &str, seat: usize) -> Result<PendingDecisionView> {
        self.games.get(id)?.get_legal_actions(seat)
    }

    pub async fn take_action(&self, id: &str, request_id: &str, action_index: usize) -> Result<InteractiveGameView> {
        self.games.get(id)?.take_action(request_id, action_index).await
    }

    pub async fn pass_priority(&self, id: &str, request_id: &str) -> Result<InteractiveGameView> {
        self.games.get(id)?.pass_priority(request_id).await
    }

    pub async fn submit_decision(&self, id: &str, request_id: &str, response: &Value) -> Result<InteractiveGameView> {
        self.games.get(id)?.submit_decision(request_id, response).await
    }

    pub fn end_game(&self, id: &str) -> Result<InteractiveGameView> { self.games.end_game(id) }

    pub async fn resume_game(&self, id: &str) -> Result<ResumeGameJobView> { self.games.resume_game(id).await }

    pub fn get_resume_job(&self, job_id: &str) -> Result<ResumeGameJobView> { self.games.get_resume_job(job_id) }

    pub fn get_interactive_game_log(&self, id: &str, offset: usize, limit: usize) -> Option<InteractiveLogPage> {
        self.games.get(id).ok().map(|game| game.log_page(offset, limit))
    }

    pub async fn get_simulation(&self, id: &str) -> Result<Option<SimulationView>> {
        let Some(row) = self.store.get_simulation(id).await? else {
            return Ok(None);
        };
        let games = self.store.list_games(id).await?;
        Ok(Some(build_simulation_view(&row, &games)?))
    }

    pub fn get_diagnostics_log(&self, lines: usize, filter: Option<&str>) -> Result<DiagnosticsLogView> {
        let contents = match std::fs::read_to_string(&self.diagnostics_log_path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                return Err(error).with_context(|| format!("read diagnostics log {}", self.diagnostics_log_path.display()));
            }
        };
        let mut matching: Vec<String> = contents
            .lines()
            .filter(|line| filter.is_none_or(|needle| line.contains(needle)))
            .map(str::to_string)
            .collect();
        if matching.len() > lines {
            matching = matching.split_off(matching.len() - lines);
        }
        Ok(DiagnosticsLogView {
            path: self.diagnostics_log_path.display().to_string(),
            lines: matching,
        })
    }

    pub async fn get_game_log(&self, game_id: &str, offset: usize, limit: usize) -> Result<Option<GameLogPage>> {
        let Some(row) = self.store.get_game(game_id).await? else {
            return Ok(None);
        };
        let summary: GameSummary = serde_json::from_str(&row.summary_json)?;
        let events: Vec<LogEvent> = serde_json::from_str(&row.log_json)?;
        let total = events.len();
        let limit = limit.clamp(1, 1_000);
        let offset = offset.min(total);
        let end = (offset + limit).min(total);
        let page = events[offset..end].to_vec();
        let next_offset = (end < total).then_some(end);
        Ok(Some(GameLogPage {
            game_id: row.id,
            simulation_id: row.simulation_id,
            game_index: row.game_index,
            seed: row.seed,
            summary,
            offset,
            limit,
            total,
            next_offset,
            events: page,
        }))
    }

    async fn resolve_decks(&self, decks: &[String], deck_names: Option<&[String]>) -> Result<Vec<DeckSnapshot>> {
        if !(2..=4).contains(&decks.len()) {
            bail!("game needs 2 to 4 decks");
        }
        if let Some(names) = deck_names {
            if names.len() != decks.len() {
                bail!("deck_names must match decks length");
            }
        }

        let mut resolved = Vec::with_capacity(decks.len());
        for (seat, input) in decks.iter().enumerate() {
            let deck = self
                .importer
                .resolve(input, &format!("Deck {}", seat + 1))
                .await
                .map_err(|error| anyhow!("seat {}: {error}", seat + 1))?;
            resolved.push(deck);
        }

        let mut catalog = self.catalog.write();
        resolved
            .into_iter()
            .enumerate()
            .map(|(seat, resolved)| {
                let validation = validate_deck_text(&mut catalog, &resolved.text);
                if !validation.valid {
                    bail!(
                        "seat {} ({}): {}",
                        seat + 1,
                        resolved.suggested_name,
                        validation.errors.join("; ")
                    );
                }
                let name = deck_names
                    .and_then(|names| names.get(seat))
                    .cloned()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or(resolved.suggested_name);
                Ok(DeckSnapshot {
                    name,
                    commander: validation.commander,
                    mainboard: validation.mainboard,
                    source: resolved.source,
                })
            })
            .collect()
    }
}
