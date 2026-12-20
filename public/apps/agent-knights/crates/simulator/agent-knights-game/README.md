# agent-knights-game

> Game service and per-game handles for Agent Knights.

Owns `GameService` and `GameHandle`/viewer/seat handles, engine lifecycle, pending game actions, the message board and message priority rounds, per-seat update streams, and game history wiring.

## Status

P3, P8 (persisted metadata, action log, replay-based resume, and background resume progress), and P9 admin operations (including background game creation with progress) implemented and tested against the fake engine driver.

## Modules

| Module       | Contents                                                                                                                                                               |
| ------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `service`    | `GameService`, `GameServiceConfig`, `CreatedGame`, async create/resume jobs, persisted metadata/setup/action-log lookups, paginated listing                            |
| `job`        | Shared closed background-job state (`InProgress(progress)`, `Ready(value)`, `Failed`) used by create/resume jobs                                                       |
| `create`     | `CreateStatus`, `CreateState`, `CreatePhase`, `CreateJob`, and creation progress phases                                                                                |
| `resume`     | `ResumeStatus`, `ResumeState`, `ResumePhase`, `ResumeJob`, and replay progress phases                                                                                  |
| `game`       | Per-game runtime state, engine task, pending action slot, message rounds/timers, update log, history writes, shutdown (`game/` submodules: `pending`, `message_round`) |
| `handle`     | `GameHandle`, `Viewer`, `SeatHandle`, `SpectatorHandle`, `AdminHandle`, `PublicHandle`                                                                                 |
| `state_view` | Role filtering/redaction of `EngineSnapshot` into public/seat/full views                                                                                               |
| `updates`    | Global update sequencing, audience filtering, cursor log with per-incarnation epochs                                                                                   |
| `error`      | `GameError`, `GameResult`                                                                                                                                              |

## Behavior notes

- Tokens are verified through the shared core verifier (JWT or compact `ak1.` seat handle) when building handles; seat/viewer capabilities are enforced by handle type and seat scope. `CreatedGame` and `GameTokens` carry both `seat_tokens` (full JWTs) and `seat_handles` (compact per-seat handles) so adapters/prompts can hand agents the short credential.
- Public state hides hands, libraries, and face-down names; seat state adds the seat's own hand and pending action; full state includes all hidden zones and pending action.
- `SeatHandle::pass_message_priority()` returns `Option<MessageRoundView>` where `None` means the round closed.
- Message priority rounds use core-owned timers that auto-pass expired responders and emit `MessagePriorityExpired`; expired seats get `MessagePriorityExpired` on late calls.
- Pending game actions carry an `expires_at` deadline (`GameSetup::action_timeout` / `GameServiceConfig::default_action_timeout`, default 120s; zero disables). When a seat misses the deadline, the game auto-submits `PendingGameAction::default_submission()` (priority passes, optional choices decline, minimal legal choice otherwise); the auto-submitted action goes through the normal validation/commit/action-log path so resume replay stays deterministic. An open table-talk/message-priority round pauses the pending deadline (`ActionDeadline::Paused` keeps the remaining budget) and emits updated `GameActionPending` events on pause and resume; closing the round restores the seat's full remaining budget.
- `GameSetup::greetings` seeds opening messages on the message board at creation; `GameSetup::silent_seats` are skipped when choosing message-round responders (and never receive `MessagePriority`). Eliminated seats derived from the engine snapshot are also skipped in responder selection and hidden from pending-action/message-priority views and update bootstraps; they may still post voluntary table talk without advancing or closing a round.
- Message rounds carry a `MessageRoundTrigger` (`manual`, `turn_start`, `round_boundary`, `significant_event`) on `MessageRoundView` so adapters can explain why a window opened.
- `GameSetup::table_talk` opens server-initiated message windows at turn boundaries (`TurnStart`), round boundaries (`RoundBoundary`), or after a significant submission resolves (`SignificantEvent`); `Off` disables server-opened windows. Silent seats are skipped when choosing the first responder.
- Engine events arrive incrementally during a turn (`EngineEvent::Events`) as well as on turn completion, so public history advances with live state. Turn-completion events are appended before metadata advances to the next turn.
- `GameActionsView::MessagePending` reports when a seat holds an active message window while no game action is pending for it.
- Submissions are parsed against the pending action's offered choices into an `AcceptedGameAction` before commit; an invalid payload returns `CoreError::InvalidGameAction`, leaves the pending action intact, and does not abort or advance the game.
- Engine-side validation is two-phase: `submit_game_action` sends the accepted payload to the engine and commits (appends to the game action log, clears the pending action, persists metadata) only while the engine waits for the commit acknowledgment. A rules rejection returns `CoreError::ActionRejected(ActionRejection)`, leaves the game `Running`, keeps the same pending action open for a corrected submission, and writes nothing to `game_actions`; a real engine/storage failure after acceptance still aborts as before.
- `GameMetadata`/`PublicGameState` and history/messages report `round` + `turn` (Round N, Turn M) derived from the engine's monotonic turn number and seat count; `GameService::verify_token` / `verify_seat_scope` let adapters resolve token-derived identities.
- `SeatHandle::subscribe_updates(after)` is cancellation-driven: dropping the `UpdateStream` cancels it. With `None`, the first batch bootstraps current pending action/message priority without replaying old chat.
- Engine raw events map into history with draw events seat-scoped and other events public; life events (`LifeLoss`/`LifeGain`/`LifePaid`) carry optional `amount` and resulting `life`, damage events carry `amount`, and thoughts from the shared timeline remain role-filtered.
- With a configured store, creation persists the resolved setup (including `priority_prompt_policy`, `simulator_revision`, deck sources, and optional explicit `simulator_revision_segments`) and each accepted action records the simulator revision + prompt policy that produced it; metadata is updated as actions, decisions, turns, finishes, and failures occur. `GameService::game_setup(game_id)` and `GameService::game_actions(game_id)` expose persisted creation setup and committed action logs for admin archive export. `GameService::resume_game(game_id)` starts a background resume job and returns a `ResumeStatus` immediately (or `Ready` with fresh tokens synchronously when the game is already live); `resume_status(game_id)` polls the same snapshot. Persisted `Running` games are rebuilt by loading the ordered action log, `spawn_replay` to the first unresolved decision, restoring persisted messages, and reattaching the engine; timeline/thought reads come from the shared store. Finished/aborted records and unknown games return `CoreError::GameNotResumable` / `GameNotFound`.
- `GameService::start_create_game(setup)` starts deck resolution, catalog loading, deck validation, and engine startup in a background job and returns `CreateStatus` immediately; `create_status(game_id)` polls the same snapshot (or reports `Ready` with fresh tokens for an already-live game). Creation progress reports `state` (`creating | ready | failed`), `phase` (`resolving_decks | loading_cards | validating_decks | starting_engine | ready | failed`), and `progress_percent`; a ready snapshot carries `metadata` and tokens. `GameService::create_game(setup)` remains the synchronous wrapper for direct callers/tests.
- Resume progress reports `state` (`resuming | ready | failed`), `phase` (`preparing_setup | loading_action_log | replaying | ready | failed`), `replayed_actions` / `total_actions`, and `progress_percent` (0–100; 100 when ready). Engine `ReplayProgress` events drive the replay counters via a progress callback; `replayed_actions` is counted against the persisted action log. A ready snapshot carries `metadata` and fresh seat/spectator/admin tokens.
- Replay resolves per-action revisions/policies from the committed action log; unversioned legacy actions fall back to `GameSetup::resolve_legacy_action(index, committed_at)` (explicit segments first, then the pre-versioning dev cutoff schedule) and old rows lacking metadata are migrated in place by the store.
- Legacy recovery: `resume_game` also accepts a pre-fix `Aborted` game whose error is `engine error: Response error: ...` and whose last action is unversioned. It removes that trailing rejected action, deletes timeline/thought entries recorded after the abort timestamp, flips metadata back to `Running`, and replays the remaining log; a legacy failed replay still persists `Aborted` with the new error.
- `AdminHandle::end_game()` (`Game::admin_end_game`) stops the engine, marks the game `Aborted` with "ended by admin", clears pending/round state, emits round-closed/finish updates, and persists metadata; `AdminHandle::clear_message_priority_round()` (`Game::admin_clear_message_round`) closes the active message round (or returns `None` when none is open). Both return `CoreError::GameFinished` on a terminal game.
- `Game::shutdown()` marks live games aborted in memory and emits the terminal update to subscribers, but leaves the persisted record `Running` so a restart can resume it.
- `Game::new` takes `GameConfig` with named fields; pending actions hold the base offer and project `expires_at` from their deadline, and message/action timers are cancelled/replaced through stored task handles plus generation tokens.
- Message sends commit the message and round transition to in-memory state before persisting; if appending to `MessageStore` fails, the game aborts with `failed to persist message: ...` instead of running with a diverged board.
- The update log retains at most 1024 entries per game. A cursor that falls behind pruned entries, belongs to another epoch, or is ahead of the log resyncs with a bootstrap batch. Cursors encode the epoch and per-epoch counter via `updates::cursor_from_parts`/`cursor_epoch`/`cursor_counter`; resumed games get a fresh epoch from `fresh_update_epoch()`.
- Resume issues an update-log epoch encoded in the high 32 bits of `UpdateCursor`; any cursor issued before the restart fails the epoch check and gets a bootstrap resync batch. Replayed decisions receive new `GameActionId`s, so pre-restart action ids fail as `StaleGameAction`.
- `resume_game` checks the resume job map before the live-game registry, and the resumed game is published to the live registry only after replay settles (success inserts it before the job becomes `Ready`; replay failure never publishes it). Finished create/resume jobs are evicted after 30 minutes.
- Replay failures (`ReplayDivergence` / `ReplayUnusedActions`) persist the game as `Aborted` with the typed error, drop it from the live registry, and mark the resume job `Failed` with the error message; a failed job stays queryable (`resume_game` returns the same failed status).
- Message rounds, their timers, and the update log are intentionally not restored; persisted messages and rounds' absence are returned after resume, and clients resync via state/history/updates.

## Boundaries

- Depends on `agent-knights-core` and `agent-knights-mtg`.
- Must not depend on thoughts, adapters, concrete store, producer, or renderer.
- Message rounds are independent from the rules engine.

## Testing

```bash
cargo test -p agent-knights-game
```

Integration tests cover privacy/token scopes, pending action validation/submission, engine-rejected action recovery, message round rotation/timeout/finish closure, concurrent message sends, message-persistence failure shutdown, shutdown update emission without persistence, greetings/silent-seat skipping, eliminated-seat message rotation/voluntary talk and bootstrap filtering, server-opened table-talk windows and `MessagePending`, action-deadline pause/resume during talk with update events, mid-turn history emission, update stream filtering/cursors/bootstrap, role-filtered history pagination, and game list pagination. Unit tests cover job state transitions, progress phases, and bounded/pruned update-log epochs.
