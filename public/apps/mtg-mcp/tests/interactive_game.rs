use std::{path::PathBuf, sync::Arc};

use mtg_mcp::core::{
    card_catalog::CardCatalog,
    decision::DecisionView,
    deck::{DeckSnapshot, validate_deck_text},
    interactive::{InteractiveGameRequest, InteractiveGames, SeatController},
    store::{SimulationStore, SqliteStore},
    view::TargetView,
};
use parking_lot::RwLock;
use serde_json::{Value, json};

fn fixture_catalog() -> Arc<RwLock<CardCatalog>> {
    let cards_json = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("cards_small.json");
    Arc::new(RwLock::new(CardCatalog::new(cards_json)))
}

fn test_deck(catalog: &Arc<RwLock<CardCatalog>>) -> DeckSnapshot {
    let deck_text = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";
    let validation = {
        let mut catalog = catalog.write();
        validate_deck_text(&mut catalog, deck_text)
    };
    assert!(validation.valid, "{:?}", validation.errors);
    DeckSnapshot {
        name: "Test Deck".to_string(),
        commander: validation.commander,
        mainboard: validation.mainboard,
        source: None,
    }
}

fn target_input(target: &TargetView) -> Value {
    if target.kind == "player" {
        json!({"kind": "player", "seat": target.id})
    } else {
        json!({"kind": "object", "id": target.id})
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn interactive_game_accepts_player_actions() {
    let catalog = fixture_catalog();
    let deck = test_deck(&catalog);
    let games = InteractiveGames::new(catalog);
    let mut view = games
        .create_game(InteractiveGameRequest {
            decks: vec![deck.clone(), deck],
            player_names: vec!["Agent".into(), "Opponent".into()],
            controllers: vec![SeatController::Human, SeatController::Policy],
            seed: 42,
            max_turns: 200,
        })
        .await
        .unwrap();

    let game = games.get(&view.game_id).unwrap();
    let seat_view = game.get_view(0).unwrap();
    assert_eq!(seat_view.view.your_hand.len(), 7);
    assert_eq!(seat_view.view.players[1].hand_count, 7);

    let mut played_land = false;
    for _ in 0..4000 {
        if view.status != "running" {
            break;
        }
        let pending = view.pending.clone().expect("running game has a pending decision");
        let request_id = pending.request_id.clone();
        let decision = game.get_legal_actions(0).unwrap();
        assert_eq!(decision.request_id, request_id);

        match &decision.decision {
            DecisionView::Priority { actions } => {
                if let Some(action) = actions.iter().find(|action| action.kind == "play_land") {
                    view = game.take_action(&request_id, action.index).await.unwrap();
                    played_land = true;
                } else {
                    view = game.pass_priority(&request_id).await.unwrap();
                }
            }
            DecisionView::SelectObjects {
                candidates, min, max, ..
            } => {
                let legal: Vec<u64> = candidates
                    .iter()
                    .filter(|candidate| candidate.legal)
                    .map(|candidate| candidate.id)
                    .collect();
                let count = (*min).min(legal.len());
                let mut objects = legal[..count].to_vec();
                if let Some(max) = max {
                    objects.truncate(*max);
                }
                view = game.submit_decision(&request_id, &json!({"objects": objects})).await.unwrap();
            }
            DecisionView::Attackers { .. } => {
                view = game.submit_decision(&request_id, &json!({"attackers": []})).await.unwrap();
            }
            DecisionView::Blockers { .. } => {
                view = game.submit_decision(&request_id, &json!({"blockers": []})).await.unwrap();
            }
            DecisionView::Boolean { .. } => {
                view = game.submit_decision(&request_id, &json!({"value": false})).await.unwrap();
            }
            DecisionView::Number { min, .. } => {
                view = game.submit_decision(&request_id, &json!({"value": min})).await.unwrap();
            }
            DecisionView::TextInput { allowed_names, .. } => {
                let value = allowed_names
                    .as_ref()
                    .and_then(|names| names.first())
                    .cloned()
                    .unwrap_or_else(|| "Plains".to_string());
                view = game.submit_decision(&request_id, &json!({"value": value})).await.unwrap();
            }
            DecisionView::SelectOptions { options, min, max, .. } => {
                let mut selected = Vec::new();
                let mut total = 0usize;
                for option in options.iter().filter(|option| option.legal) {
                    let cost = option.point_cost.max(1) as usize;
                    if total + cost > *max {
                        continue;
                    }
                    selected.push(option.index);
                    total += cost;
                    if total >= *min {
                        break;
                    }
                }
                view = game
                    .submit_decision(&request_id, &json!({"options": selected}))
                    .await
                    .unwrap();
            }
            DecisionView::Order { items, .. } => {
                let objects: Vec<u64> = items.iter().map(|item| item.id).collect();
                view = game.submit_decision(&request_id, &json!({"objects": objects})).await.unwrap();
            }
            DecisionView::Distribute {
                total,
                targets,
                min_per_target,
                ..
            } => {
                let distribution: Vec<Value> = if *total == 0 || targets.is_empty() {
                    Vec::new()
                } else {
                    let target = &targets[0];
                    let amount = (*total).max(*min_per_target);
                    vec![json!({"target": target_input(&target.target), "amount": amount})]
                };
                view = game
                    .submit_decision(&request_id, &json!({"distribution": distribution}))
                    .await
                    .unwrap();
            }
            DecisionView::Colors {
                count, available_colors, ..
            } => {
                let color = available_colors.first().cloned().unwrap_or_else(|| "white".to_string());
                let colors = vec![color; *count as usize];
                view = game.submit_decision(&request_id, &json!({"colors": colors})).await.unwrap();
            }
            DecisionView::Counters {
                available, min_total, ..
            } => {
                let mut allocations = Vec::new();
                if *min_total > 0 {
                    if let Some(option) = available.first() {
                        allocations.push(json!({
                            "index": option.index,
                            "count": (*min_total).min(option.available as u64) as u32
                        }));
                    }
                }
                view = game
                    .submit_decision(&request_id, &json!({"allocations": allocations}))
                    .await
                    .unwrap();
            }
            DecisionView::Partition { .. } => {
                view = game.submit_decision(&request_id, &json!({"objects": []})).await.unwrap();
            }
            DecisionView::Proliferate { .. } => {
                view = game
                    .submit_decision(&request_id, &json!({"permanents": [], "players": []}))
                    .await
                    .unwrap();
            }
            DecisionView::Targets { requirements, .. } => {
                let mut targets = Vec::new();
                for requirement in requirements {
                    for target in requirement.legal_targets.iter().take(requirement.min_targets) {
                        targets.push(target_input(target));
                    }
                }
                view = game.submit_decision(&request_id, &json!({"targets": targets})).await.unwrap();
            }
            DecisionView::ManaPayment { payable, .. } => {
                let action = if *payable { "confirm" } else { "cancel" };
                view = game.submit_decision(&request_id, &json!({"action": action})).await.unwrap();
            }
        }
    }

    assert!(played_land, "agent should have had a chance to play a land");
    assert_eq!(
        view.status,
        "completed",
        "game should finish: {}",
        view.reason.clone().unwrap_or_default()
    );
    assert!(!game.log_page(0, 5).events.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn interactive_game_resumes_from_store() {
    let db_path = std::env::temp_dir().join(format!(
        "mtg-mcp-resume-{}.sqlite3",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let store: Arc<dyn SimulationStore> = Arc::new(
        SqliteStore::connect(&format!("sqlite://{}", db_path.display()))
            .await
            .unwrap(),
    );
    let catalog = fixture_catalog();
    let deck = test_deck(&catalog);
    let games = InteractiveGames::new(catalog.clone()).with_store(store.clone());
    let view = games
        .create_game(InteractiveGameRequest {
            decks: vec![deck.clone(), deck],
            player_names: vec!["Agent".into(), "Opponent".into()],
            controllers: vec![SeatController::Human, SeatController::Policy],
            seed: 42,
            max_turns: 200,
        })
        .await
        .unwrap();
    let game = games.get(&view.game_id).unwrap();
    let pending = view.pending.clone().unwrap();
    let decision = game.get_legal_actions(0).unwrap();
    assert_eq!(decision.request_id, pending.request_id);
    let decision_index = match &decision.decision {
        DecisionView::Priority { actions } => actions
            .iter()
            .find(|action| action.kind == "play_land")
            .map(|action| action.index)
            .unwrap_or(0),
        other => panic!("expected priority decision, got {}", other.kind()),
    };
    let after_action = game.take_action(&pending.request_id, decision_index).await.unwrap();
    assert_eq!(after_action.status, "running");
    let expected_pending = after_action.pending.clone().expect("next pending decision");
    let expected_turn = after_action.turn;
    let expected_phase = after_action.phase.clone();

    drop(game);
    drop(games);

    let resumed_games = InteractiveGames::new(catalog).with_store(store);
    let mut job = resumed_games.resume_game(&view.game_id).await.unwrap();
    for _ in 0..200 {
        if job.status != "replaying" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        job = resumed_games.get_resume_job(&job.job_id).unwrap();
    }
    assert_eq!(job.status, "ready");
    let resumed = resumed_games.get(&view.game_id).unwrap().update_view();
    assert_eq!(resumed.status, "running");
    assert_eq!(resumed.turn, expected_turn);
    assert_eq!(resumed.phase, expected_phase);
    assert_eq!(
        resumed.pending.map(|pending| pending.request_id),
        Some(expected_pending.request_id)
    );
    let _ = std::fs::remove_file(&db_path);
}
