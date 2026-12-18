use std::{path::PathBuf, sync::Arc};

use mtg_mcp::core::{
    card_catalog::CardCatalog,
    decision::DecisionView,
    deck::{DeckSnapshot, validate_deck_text},
    interactive::{InteractiveGameRequest, InteractiveGames, SeatController},
    view::TargetView,
};
use parking_lot::Mutex;
use serde_json::{Value, json};

fn fixture_catalog() -> Arc<Mutex<CardCatalog>> {
    let cards_json = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("cards_small.json");
    Arc::new(Mutex::new(CardCatalog::new(cards_json)))
}

fn test_deck(catalog: &Arc<Mutex<CardCatalog>>) -> DeckSnapshot {
    let deck_text = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";
    let validation = {
        let mut catalog = catalog.lock();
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
