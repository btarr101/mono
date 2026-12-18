use std::path::PathBuf;

use mtg_mcp::core::{
    card_catalog::CardCatalog,
    deck::{DeckSnapshot, validate_deck_text},
    game::{GameSetup, run_game},
};

#[test]
fn four_player_commander_game_completes() {
    let cards_json = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("cards_small.json");
    let mut catalog = CardCatalog::new(cards_json);
    let deck_text = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";
    let validation = validate_deck_text(&mut catalog, deck_text);
    assert!(validation.valid, "{:?}", validation.errors);

    let deck = DeckSnapshot {
        name: "Test Deck".to_string(),
        commander: validation.commander,
        mainboard: validation.mainboard,
        source: None,
    };
    let setup = GameSetup {
        player_names: vec!["Alice".into(), "Bob".into(), "Carol".into(), "Dave".into()],
        decks: vec![deck; 4],
        seed: 42,
        max_turns: 200,
    };
    let outcome = run_game(&mut catalog, &setup).expect("game should run");
    eprintln!("{:#?}", outcome.summary);
    assert_eq!(outcome.summary.status, "completed");
}
