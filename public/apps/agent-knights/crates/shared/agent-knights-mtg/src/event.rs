use agent_knights_core::SeatId;
use ironsmith::game_state::GameState;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawGameEvent {
    pub turn: u32,
    pub kind: String,
    pub actor: Option<SeatId>,
    pub object: Option<String>,
    pub source: Option<String>,
    pub summary: String,
}

/// Extract only event records that appeared since the last call.
///
/// Tracking a cursor avoids repeatedly cloning the whole turn history and
/// emitting duplicate history entries every turn.
pub fn extract_new_events(game: &GameState, cursor: &mut usize, turn: u32) -> Vec<RawGameEvent> {
    let records = &game.turn_store.turn_history.event_records;
    if records.len() < *cursor {
        *cursor = 0;
    }

    let events = records
        .iter()
        .skip(*cursor)
        .map(|record| {
            let event = &record.event;
            let object = record
                .object_snapshot
                .as_ref()
                .map(|snapshot| snapshot.name.clone())
                .or_else(|| event.snapshot().map(|snapshot| snapshot.name.clone()));
            let source = record.source_snapshot.as_ref().map(|snapshot| snapshot.name.clone());
            let actor = event
                .player()
                .or_else(|| record.object_snapshot.as_ref().map(|snapshot| snapshot.controller))
                .or_else(|| record.source_snapshot.as_ref().map(|snapshot| snapshot.controller))
                .map(|player| SeatId::from_index(player.index()));
            let kind = format!("{:?}", event.kind());
            let mut summary = kind.clone();
            if let Some(object) = &object {
                summary.push_str(": ");
                summary.push_str(object);
            }
            if let Some(source) = &source {
                summary.push_str(" (");
                summary.push_str(source);
                summary.push(')');
            }
            RawGameEvent {
                turn,
                kind,
                actor,
                object,
                source,
                summary,
            }
        })
        .collect();

    *cursor = records.len();
    events
}
