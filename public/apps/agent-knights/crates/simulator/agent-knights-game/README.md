# agent-knights-game

> Game service and per-game handles for Agent Knights.

Owns `GameService` and `GameHandle`/viewer/seat handles, engine lifecycle, pending game actions, the message board and message priority rounds, per-seat update streams, and game history wiring.

## Status

P3 implemented and tested against the fake engine driver.

## Modules

| Module       | Contents                                                                                                              |
| ------------ | --------------------------------------------------------------------------------------------------------------------- |
| `service`    | `GameService`, `GameServiceConfig`, `CreatedGame`, paginated game listing                                             |
| `game`       | Per-game runtime state, engine task, pending action slot, message rounds/timers, update log, history writes, shutdown |
| `handle`     | `GameHandle`, `Viewer`, `SeatHandle`, `SpectatorHandle`, `AdminHandle`, `PublicHandle`                                |
| `state_view` | Role filtering/redaction of `EngineSnapshot` into public/seat/full views                                              |
| `updates`    | Global update sequencing, audience filtering, cursor log                                                              |
| `error`      | `GameError`, `GameResult`                                                                                             |

## Behavior notes

- Tokens are verified through the shared JWT verifier when building handles; seat/viewer capabilities are enforced by handle type and seat scope.
- Public state hides hands, libraries, and face-down names; seat state adds the seat's own hand and pending action; full state includes all hidden zones and pending action.
- `SeatHandle::pass_message_priority()` returns `Option<MessageRoundView>` where `None` means the round closed.
- Message priority rounds use core-owned timers that auto-pass expired responders and emit `MessagePriorityExpired`; expired seats get `MessagePriorityExpired` on late calls.
- `GameSetup::greetings` seeds opening messages on the message board at creation; `GameSetup::silent_seats` are skipped when choosing message-round responders (and never receive `MessagePriority`).
- `GameSetup::table_talk` opens server-initiated message windows at turn boundaries (`TurnStart`), round boundaries (`RoundBoundary`), or after a significant submission resolves (`SignificantEvent`); `Off` disables server-opened windows. Silent seats are skipped when choosing the first responder.
- Engine events arrive incrementally during a turn (`EngineEvent::Events`) as well as on turn completion, so public history advances with live state. Turn-completion events are appended before metadata advances to the next turn.
- `GameActionsView::MessagePending` reports when a seat holds an active message window while no game action is pending for it.
- Submissions are parsed against the pending action's offered choices into an `AcceptedGameAction` before commit; an invalid payload returns `CoreError::InvalidGameAction`, leaves the pending action intact, and does not abort or advance the game.
- `GameMetadata`/`PublicGameState` and history/messages report `round` + `turn` (Round N, Turn M) derived from the engine's monotonic turn number and seat count; `GameService::verify_token` / `verify_seat_scope` let adapters resolve token-derived identities.
- `SeatHandle::subscribe_updates(after)` is cancellation-driven: dropping the `UpdateStream` cancels it. With `None`, the first batch bootstraps current pending action/message priority without replaying old chat.
- Engine raw events map into history with draw events seat-scoped and other events public; thoughts from the shared timeline remain role-filtered.

## Boundaries

- Depends on `agent-knights-core` and `agent-knights-mtg`.
- Must not depend on thoughts, adapters, concrete store, producer, or renderer.
- Message rounds are independent from the rules engine.

## Testing

```bash
cargo test -p agent-knights-game
```

Integration tests cover privacy/token scopes, pending action validation/submission, message round rotation/timeout/finish closure, greetings/silent-seat skipping, server-opened table-talk windows and `MessagePending`, mid-turn history emission, update stream filtering/cursors/bootstrap, role-filtered history pagination, and game list pagination.
