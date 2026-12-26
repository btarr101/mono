#![allow(dead_code)]

use std::{
    path::{Path, PathBuf},
    time::{Duration as StdDuration, Instant, SystemTime, UNIX_EPOCH},
};

use agent_knights_core::{
    GameActionChoices, GameActionId, GameMetadata, GameSetup, HistoryPage, HistoryPayload, PendingGameAction, PriorityActionView,
    SeatId, SeatSetup, TokenConfig, UpdateEvent,
};
use agent_knights_game::{GameHandle, SeatHandle};
use agent_knights_mtg::{EnginePlayer, EngineSnapshot, RawGameEvent};
use agent_knights_simulator::{SimulatorConfig, StoreConfig};
use chrono::Duration;

pub const DECK: &str = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains\n";

pub fn fixture_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared/agent-knights-mtg/tests/fixtures/cards_small.json")
}

pub fn temp_db_path(label: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("agent-knights-{label}-{}-{nanos}.sqlite", std::process::id()))
}

pub fn cleanup_db(path: &Path) {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut os = path.as_os_str().to_owned();
        os.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(os));
    }
}

pub fn token_config(secret: &str) -> TokenConfig {
    TokenConfig::new("agent-knights", secret.as_bytes().to_vec(), Duration::seconds(3600))
}

pub fn simulator_config(store: StoreConfig, secret: &str, message_timeout: Duration) -> SimulatorConfig {
    SimulatorConfig::new(fixture_path())
        .with_token_config(token_config(secret))
        .with_store(store)
        .with_default_max_turns(5)
        .with_default_message_timeout(message_timeout)
}

pub fn setup(decks: Vec<String>) -> GameSetup {
    GameSetup {
        seats: decks.into_iter().map(SeatSetup::new).collect(),
        base_seed: Some(7),
        max_turns: Some(1),
        message_timeout: None,
        action_timeout: None,
        table_talk: None,
        tts_enabled: None,
        tts_speed: None,
        tts_instructions: None,
        priority_prompt_policy: None,
        simulator_revision: None,
        simulator_revision_segments: None,
        lazy_priority_seats: None,
    }
}

pub fn priority_action(seat: SeatId) -> PendingGameAction {
    PendingGameAction::new(
        GameActionId::new(),
        seat,
        GameActionChoices::Priority {
            actions: vec![PriorityActionView {
                index: 0,
                kind: "pass_priority".to_owned(),
                label: "Pass priority".to_owned(),
            }],
        },
    )
}

pub fn boolean_action(seat: SeatId) -> PendingGameAction {
    PendingGameAction::new(
        GameActionId::new(),
        seat,
        GameActionChoices::Boolean {
            description: "Accept?".to_owned(),
            can_accept: true,
            source: None,
            source_name: None,
        },
    )
}

pub fn number_action(seat: SeatId) -> PendingGameAction {
    PendingGameAction::new(
        GameActionId::new(),
        seat,
        GameActionChoices::Number {
            description: "Choose a number".to_owned(),
            min: 1,
            max: 3,
            is_x_value: false,
            source: None,
        },
    )
}

pub fn raw_event(kind: &str, actor: SeatId, summary: &str) -> RawGameEvent {
    RawGameEvent {
        turn: 1,
        kind: kind.to_owned(),
        category: agent_knights_core::HistoryEventCategory::from_legacy_kind(kind),
        actor: Some(actor),
        object: Some(summary.to_owned()),
        source: None,
        summary: summary.to_owned(),
        amount: None,
        life: None,
    }
}

pub fn snapshot_with_hands(seats: usize) -> EngineSnapshot {
    EngineSnapshot {
        round: 1,
        turn: 1,
        phase: "main1".to_owned(),
        step: None,
        active_seat: Some(SeatId::from_index(0)),
        priority_seat: Some(SeatId::from_index(0)),
        players: (0..seats)
            .map(|index| {
                let seat = SeatId::from_index(index);
                EnginePlayer {
                    public: agent_knights_core::PublicPlayerState {
                        seat,
                        player_name: format!("Player {}", index + 1),
                        eliminated: false,
                        life: 40,
                        hand_size: 1,
                        library_size: 1,
                        graveyard: Vec::new(),
                        exile: Vec::new(),
                        command_zone: Vec::new(),
                        poison_counters: 0,
                        commander_damage: Vec::new(),
                    },
                    hand: vec![agent_knights_core::GameObjectView {
                        object_id: agent_knights_core::GameObjectId::from_raw(index as u64 * 10 + 1),
                        name: format!("Seat {index} Secret"),
                        zone: agent_knights_core::ZoneKind::Hand,
                        owner: seat,
                        controller: seat,
                        tapped: false,
                        face_down: false,
                        is_commander: false,
                        mana_cost: None,
                        type_line: "Creature".to_owned(),
                        power: Some(2),
                        toughness: Some(2),
                        counters: Default::default(),
                        attached_to: None,
                        attachments: Vec::new(),
                        buffs: Vec::new(),
                        command_tax: 0,
                    }]
                    .into(),
                    library: Vec::new().into(),
                }
            })
            .collect(),
        battlefield: Vec::new(),
        stack: Vec::new(),
        combat: None,
    }
}

pub async fn wait_for_pending(seat: &SeatHandle) -> PendingGameAction {
    let mut stream = seat.subscribe_updates(None).unwrap();
    loop {
        let batch = stream.next().await.expect("update stream closed");
        if let Some(action) = pending_action_in(&batch.events) {
            return action;
        }
    }
}

pub async fn wait_for_terminal(game: &GameHandle) -> GameMetadata {
    let deadline = Instant::now() + StdDuration::from_secs(2);
    loop {
        let metadata = game.metadata();
        if metadata.is_terminal() {
            return metadata;
        }
        assert!(Instant::now() < deadline, "game did not reach a terminal state");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
}

pub fn summaries(history: &HistoryPage) -> Vec<String> {
    history
        .events
        .iter()
        .filter_map(|event| match &event.payload {
            HistoryPayload::Game(game) => Some(game.summary.clone()),
            HistoryPayload::ThoughtRecorded(_) => None,
        })
        .collect()
}

pub fn pending_action_in(events: &[UpdateEvent]) -> Option<PendingGameAction> {
    events.iter().find_map(|event| match event {
        UpdateEvent::GameActionPending(action) => Some(action.as_ref().clone()),
        UpdateEvent::MessagePosted(_)
        | UpdateEvent::MessagePriority(_)
        | UpdateEvent::MessagePriorityExpired { .. }
        | UpdateEvent::MessageRoundClosed { .. }
        | UpdateEvent::GameFinished(_) => None,
    })
}
