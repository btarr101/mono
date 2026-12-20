# agent-knights implementation plan

Derived from `agent-knights-arch.md`. This plan breaks the architecture into small, ordered tasks so we can build and verify the system incrementally.

Primary v1 target: a playable, controller-driven Commander game over local MCP stdio, with the transport-neutral core underneath. Producer and Renderer follow once the simulator and recording artifacts exist.

## Milestone map

| Milestone | Scope                                                | Crates                                                                         | Depends on |
| --------- | ---------------------------------------------------- | ------------------------------------------------------------------------------ | ---------- |
| P0        | Workspace scaffold and dependency boundaries         | all skeletons                                                                  | —          |
| P1        | Core domain, JWT auth, timeline contracts            | `agent-knights-core`                                                           | P0         |
| P2        | MTG catalog, deck import, Ironsmith bridge           | `agent-knights-mtg`                                                            | P1         |
| P3        | Game service, handles, actions, messages, updates    | `agent-knights-game`                                                           | P1, P2     |
| P4        | Thoughts service and journal                         | `agent-knights-thoughts`                                                       | P1         |
| P5        | Persistence traits and SQLite/memory implementations | `agent-knights-store`                                                          | P1         |
| P6        | Simulator facade, MCP stdio adapter, CLI bin         | `agent-knights-simulator`, `agent-knights-mcp`, `bins/agent-knights-simulator` | P3, P4, P5 |
| P7        | End-to-end multi-agent validation                    | integration tests                                                              | P6         |
| P8        | Replay/resume from persisted setup and action log    | `agent-knights-core`, `game`, `mtg`, `store`, `simulator`                      | P5, P6     |
| P9        | Spectator/admin web adapter and frontend             | `agent-knights-web`, frontend assets                                           | P6, P8     |
| P10       | Recording artifacts                                  | `agent-knights-artifacts`, simulator recorder                                  | P3, P5     |
| P11       | Producer stages                                      | `agent-knights-producer`, stage crates                                         | P10        |
| P12       | Renderer and backends                                | `agent-knights-renderer`, blender/ffmpeg crates                                | P11        |
| P13       | Deferred hardening and hosted transport              | follow-ups                                                                     | P6+        |
| P14       | Multi-node sticky single-owner deployment (deferred) | hosted adapter, shared store/index                                             | P5, P13    |

```mermaid
graph TD
    P0 --> P1
    P1 --> P2
    P1 --> P4
    P1 --> P5
    P2 --> P3
    P3 --> P6
    P4 --> P6
    P5 --> P6
    P6 --> P7
    P5 --> P8
    P6 --> P8
    P6 --> P9
    P8 --> P9
    P3 --> P10
    P5 --> P10
    P10 --> P11
    P11 --> P12
```

Conventions:

- Paths below are relative to `public/apps/agent-knights/`.
- Checkboxes are implementation tasks; each task should land with its tests.
- Keep existing `public/apps/mtg-mcp` untouched as the reference implementation while porting pieces into the new workspace.

## P0 — Workspace scaffold

Goal: create the nested workspace and encode dependency directions before writing behavior.

### P0.1 Workspace manifests

- [x] Create root `Cargo.toml` with workspace members for the nested globs:
    - `crates/shared/agent-knights-*`
    - `crates/simulator/agent-knights-*`
    - `crates/simulator/adapters/agent-knights-*`
    - `crates/producer/agent-knights-*`
    - `crates/producer/stages/agent-knights-*`
    - `crates/renderer/agent-knights-*`
    - `crates/renderer/backends/agent-knights-*`
    - `bins/*`
- [x] Use edition 2024 and centralize shared dependency versions in `[workspace.dependencies]`.
- [x] Add `.gitignore` for `target/` and local data/db files.

### P0.2 Crate skeletons

- [x] Create `lib.rs` / `main.rs` skeleton for every crate/package in the PRD layout.
- [x] Create thin `bins/` composition-root skeletons.
- [x] Wire allowed dependencies up front:
    - `agent-knights-core`: minimal shared deps only; no subsystem crates.
    - `agent-knights-mtg`: `core` + Ironsmith/card/deck dependencies.
    - `agent-knights-artifacts`: serialization/time only; no subsystem crates.
    - `agent-knights-store`: `core` + `artifacts` + persistence deps.
    - `agent-knights-thoughts`: `core` only (no `agent-knights-game`).
    - `agent-knights-game`: `core` + `agent-knights-mtg`.
    - `agent-knights-simulator`: composes `core`, `mtg`, `game`, `thoughts`, `store`.
    - `agent-knights-mcp`: `core`, `game`, `thoughts`; never the concrete store.
    - Producer/renderer crates depend on artifacts, not simulator runtime.
- [x] Add crate-level `README.md` or module docs recording each crate's responsibility and forbidden dependencies.

### P0.3 Verification

- [x] `cargo check --workspace` passes.
- [x] `cargo test --workspace` passes with empty/placeholder tests.
- [x] Confirm the workspace graph with `cargo tree` for the boundary-sensitive crates (`core`, `thoughts`, `mcp`, producer stages).

## P1 — `agent-knights-core`

Goal: shared domain types, typed errors, stateless JWT verification, and timeline contracts. No MCP DTOs, no `serde_json::Value`, no concrete storage.

### P1.1 Identifiers, scope, errors

- [x] Add newtypes: `GameId`, `SeatId`, `GameActionId`, `MessageId`, `MessageRoundId`, `ThoughtId`, `UpdateCursor`, `TimelineSeq`, and `GameObjectId`.
- [x] Add `SeatScope { game_id, seat }`.
- [x] Add `CoreError` / domain errors (`GameNotFound`, `InvalidToken`, `ExpiredToken`, `WrongTokenScope`, `NotYourMessagePriority`, `MessageRoundBusy`, `MessagePriorityExpired`, `NoPendingGameAction`, `StaleGameAction`, `PendingPlayerMismatch`, `InvalidGameAction`, `GameFinished`, pagination errors, etc.) using `thiserror`.
- [x] Keep IDs/display/parse conversions tested.

### P1.2 Stateless JWT tokens

- [x] Implement claims: `iss`, `game_id`, `role`, optional `seat`, `iat`, `exp`, `jti`.
- [x] Implement strict signer/verifier:
    - HS256 only, strictly validated.
    - Verify signature, expiry, issuer, `game_id` match, role/seat consistency.
    - Reject tokens whose role/seat claims are inconsistent or whose game does not match the requested game.
- [x] Add typed token helpers/wrappers (`Token`, `SeatToken`, `SpectatorToken`, `AdminToken`) with redacted `Debug`.
- [x] Add signer configuration with issuer, TTL defaults, and ephemeral per-process secret for local v1.
- [x] Tests: valid seat/spectator/admin tokens; wrong game; expired token; wrong algorithm; wrong issuer/secret/tampering; missing seat claim; spectator/admin rejected for seat operations.

### P1.3 Domain types

- [x] Role/view types: `TokenRole`, `ViewerRole`, viewer/view selection types, `GameMetadata`, `GameListPage`.
- [x] State views: `GameStateView` tagged `Public` / `Seat` / `Full` with zone/player/stack/combat structures needed by the browser and MCP adapter.
- [x] Game action domain types:
    - `PendingGameAction { action_id, seat, prompt, choices }` with `kind()` derived from choices and `GameActionChoices` covering all decision shapes.
    - `GameActionsView` (`Pending`, `Waiting`, terminal status).
    - `GameActionPayload` typed enum for priority (`action_index`) and all decision shapes: `Boolean`, `Number`, `Text`, `Objects`, `Options`, `Targets`, `Attackers`, `Blockers`, `Distribution`, `Colors`, `Counters`, `Partition`, `Proliferate`, `ManaPayment`.
    - `SubmissionOutcome`.
- [x] Messaging/update types:
    - `GameMessage`, `MessagePage`, `MessagePageRequest`, `MessageRoundView`.
    - `UpdateEvent` (`MessagePosted`, `MessagePriority`, `MessagePriorityExpired`, `MessageRoundClosed`, `GameActionPending`, `GameFinished`), `UpdateBatch`, cursor type.
- [x] History/timeline types: `HistoryEvent`, visibility scope, `HistoryPageRequest`, `HistoryPage`, `ThoughtRecorded`.
- [x] Pagination request/response types for games, history, messages, thoughts.

### P1.4 Timeline contract and filtering

- [x] Define `GameTimeline` append-only contract with monotonic sequencing per `game_id`.
- [x] Define event visibility (`Public`, `Seat(SeatId)`, full/hidden as needed) so role filtering is deterministic.
- [x] Provide an in-memory timeline implementation for tests/local use, plus role-filter helper for history queries.
- [x] Define storage traits needed by services (game setup/action log, thoughts, timeline, messages) in core, so concrete implementations live in `agent-knights-store` without services depending on the concrete store.
- [x] Tests: monotonic sequence, pagination boundaries, role filtering (public hides hands/private events/thoughts; seat sees own; spectator/admin see full).

### P1.5 Build gate

- [x] Core tests cover token, filtering, pagination, and ID behavior.
- [x] `cargo check -p agent-knights-core` has no dependency on simulator/store/mcp crates.

## P2 — `agent-knights-mtg`

Goal: build fresh MTG/engine support in `agent-knights-mtg` with typed boundaries and performance-conscious catalog/event handling. Reference `mtg-mcp` only; do not port its simulation loop.

### P2.1 Card catalog and deck handling

- [x] Implement fresh `catalog`, `sync`, `deck`, and `import` modules.
- [x] Keep deck input support used by `create_game`: raw decklist text, file path, Moxfield, and Archidekt URLs.
- [x] Return typed validation/resolution errors (`MtgError`) instead of ad-hoc strings/`anyhow` at the boundary.
- [x] Add a fixture catalog (`tests/fixtures/cards_small.json`) and test catalog/deck/import behavior.

### P2.2 Engine session bridge

- [x] Extract an engine-driver boundary in this crate so `agent-knights-game` can be tested without Ironsmith:
    - spawn a game session from prepared decks/setup/seed/max turns;
    - receive raw game events/progress/status;
    - receive blocking decision requests;
    - receive typed replies for each decision kind;
    - cancel/shutdown.
- [x] Implement the real Ironsmith backend on a dedicated engine thread.
- [x] Bridge blocking `DecisionMaker` callbacks to async channels/oneshot replies without blocking the Tokio runtime.
- [x] Exclude simulation, built-in policy seats, resume, and diagnostics behavior.

### P2.3 Typed decision mapping

- [x] Map Ironsmith decision contexts into core `GameActionChoices` / `PendingGameAction` shapes.
- [x] Replace `serde_json::Value` response parsing with one exhaustive conversion from `GameActionPayload` to typed `EngineReply`.
- [x] Cover priority/action index (including pass as an explicit action index), boolean, number, text, objects, options, order via objects, targets, attackers, blockers, distribution, colors, counters, partition, proliferate, and mana payment.
- [x] Use exhaustive matches without catch-all arms so new decision kinds fail compilation.

### P2.4 State and event extraction

- [x] Extract raw state into `EngineSnapshot` separated into public and hidden zones so the game service can filter by role.
- [x] Extract raw engine events with an incremental cursor for mapping to core history with visibility.
- [x] Keep role-specific redaction/filtering out of this crate; it belongs to `agent-knights-game`.

### P2.5 Tests

- [x] Deck parsing/import/validation and catalog cache tests.
- [x] Decision choice/payload conversion tests and context-bound mappings.
- [x] Engine smoke test with fixture cards/decks.
- [x] Fake `EngineDriver` implementation usable by game-service tests.

## P3 — `agent-knights-game`

Goal: implement `GameService`, handles, engine lifecycle, game actions, messaging rounds, and update streams.

### P3.1 Game runtime and lifecycle

- [x] Create an Arc-owned `Game` runtime object: metadata, status, engine task, pending action slot, message state, update log, timeline reference.
- [x] Status transitions: running -> finished/aborted -> terminal; record winner/reason/error.
- [x] Spawn engine session on `create_game`; propagate engine failures as terminal aborted games.
- [x] On finish: clear pending action, close active message round, emit `GameFinished` to all watchers.
- [x] Shutdown path stops engines and clears pending/round state for live games.

### P3.2 `GameService` and lookups

- [x] `create_game(setup)`:
    - validate/resolve decks via `agent-knights-mtg`;
    - create/start game, persist setup when a store is configured, issue seat/spectator/admin tokens;
    - return `{ game: GameHandle, metadata, seat_tokens, spectator_token, admin_token }`.
- [x] `games(page)` returns paginated public metadata sorted newest-first with stable game-id tie-break.
- [x] `game(game_id)` returns a handle or `GameNotFound`.
- [x] Config defaults include `default_max_turns` and `default_message_timeout`; signing TTL comes from `TokenSigner` config.

### P3.3 Handles, privacy, and views

- [x] Implement cheap-clone handles: `GameHandle`, `Viewer` (`Public | Seat | Spectator | Admin`), `SeatHandle`, `SpectatorHandle`, `AdminHandle`, `PublicHandle`.
- [x] `GameHandle::viewer(Option<&Token>)` verifies and resolves role handles; no public `authenticate` method.
- [x] `GameHandle::seat(&SeatToken)` rejects non-seat/wrong-game tokens.
- [x] `GameHandle::metadata()` returns public metadata only.
- [x] `Viewer::state()` role filtering:
    - public: public zones/life/board, no hands/libraries, face-down names redacted;
    - seat: own hand, scoped state, own pending action, no other hidden info;
    - spectator/admin: full unredacted state.
- [x] `Viewer::history(page)` reads the shared timeline with role filtering; includes allowed `ThoughtRecorded` entries.
- [x] `Viewer::messages(page)` returns the public board page and current message round view.
- [x] Tests: privacy matrix, cross-game token rejection, wrong-role handle rejection, metadata never leaks hidden state.

### P3.4 Pending game actions

- [x] Map engine decision requests into `PendingGameAction`; set pending seat.
- [x] Emit `GameActionPending` only to the pending seat's update stream.
- [x] `SeatHandle::get_game_actions()` returns `Pending` / `Waiting` / terminal immediately.
- [x] `SeatHandle::submit_game_action(action_id, payload)`:
    - reject no pending action, stale `action_id`, another seat's pending action, wrong payload kind;
    - convert via mtg bridge, reply to engine, clear pending;
    - persist committed action record when a store is configured;
    - return `SubmissionOutcome`.
- [x] Tests: stale action id, cross-seat submission, payload kind mismatch, pass priority via action index, duplicate submit rejection.

### P3.5 Message board and message priority rounds

- [x] Implement append-only per-game public message log with monotonic `message_id` and pagination (`after`/`limit`).
- [x] Implement message-round state machine independently from the engine:
    - idle board: any seat `send_message` appends and creates a round whose responder is the next seat after the sender;
    - only current responder may send or pass;
    - send resets consecutive-pass count and advances responder;
    - round closes after all seats pass consecutively since the last message;
    - core-owned deadline `expires_at = now + message_timeout`;
    - timeout auto-passes responder, emits `MessagePriorityExpired`, advances normally, and late calls return `MessagePriorityExpired`;
    - non-responder send returns `NotYourMessagePriority`;
    - game finish closes active round and rejects new sends with `GameFinished`.
- [x] Message actions never touch engine state or pending game actions; a seat can hold a pending game action and message priority simultaneously.
- [x] Deadline behavior tested deterministically with Tokio paused time.
- [x] Tests: idle start, responder rotation, all-pass close, timeout auto-pass, late reply, non-responder rejection, simultaneous action + message prompt, finish closure.

### P3.6 Update stream and cursors

- [x] Implement per-game event sequencing and per-seat filtered update buffers/log.
- [x] `SeatHandle::subscribe_updates(after: Option<UpdateCursor>)`:
    - cancellation-driven stream with no `timeout_ms` in core (drop cancels);
    - `None` returns initial batch with current pending action/message priority for that seat, without replaying old chat;
    - `Some(cursor)` replays only events after the cursor, filtered to that seat;
    - events: public `MessagePosted`, seat-only `MessagePriority`, `MessagePriorityExpired`, `MessageRoundClosed`, seat-only `GameActionPending`, `GameFinished`;
    - event sequencing prevents missed events between cursor creation and subscription.
- [x] Tests: cursor continuity, filtering per seat, bootstrap semantics, stream drop, multiple concurrent seats.

### P3.7 History wiring

- [x] Map engine raw events to `HistoryEvent` with visibility (draws seat-scoped, other events public) and append to the shared timeline.
- [x] Ensure `Viewer::history` pages game events and `ThoughtRecorded` entries consistently.
- [x] Tests: public/seat/full history filtering, pagination, ordering.

## P4 — `agent-knights-thoughts`

Goal: independent seat-scoped thought journal sharing only core contracts and the game timeline.

### P4.1 Service and handles

- [x] `ThoughtService::journal(&SeatToken) -> Result<ThoughtJournal>` verifies the seat token and binds `(game_id, seat)` from claims; reject public/spectator/admin with `WrongTokenScope`.
- [x] Ensure `agent-knights-thoughts/Cargo.toml` depends only on `agent-knights-core` (no game dependency).

### P4.2 Record and read

- [x] `ThoughtJournal::record(text)` returns `Thought { thought_id, game_id, seat, text, created_at }` with monotonic per-seat id and appends `ThoughtRecorded` to the shared `GameTimeline`.
- [x] `ThoughtJournal::entries(page)` pages this seat's thoughts chronologically by `after`/`limit`; immediate, no long-poll.
- [x] Persist via shared storage trait if enabled (timeline already stores entries); no foreign-key lookup in `GameService`.

### P4.3 Tests

- [x] Token scope rejection matrix.
- [x] Seat isolation: one seat cannot read another seat's journal.
- [x] Timeline integration: recorded thought appears as `ThoughtRecorded` in the shared timeline.
- [x] Pagination and ordering.

## P5 — `agent-knights-store`

Goal: concrete persistence implementations for the core storage/timeline traits. Live games stay in memory; persistence is write-through and does not imply resume/replay yet.

### P5.1 Implementations

- [x] Implement in-memory store/timeline for local/test use.
- [x] Implement SQLite store via `rusqlite` (later offloaded to `spawn_blocking` when traits became async):
    - game setup metadata;
    - committed game-action log;
    - timeline/history entries (including `ThoughtRecorded`);
    - message board entries;
    - thoughts (stored separately from timeline).
- [x] Keep persistence records/DTOs inside this crate; do not leak row shapes into core.
- [x] Ensure append operations assign monotonic sequence values atomically.

### P5.2 Schema and migrations

- [x] Add SQLite schema/migration setup (`PRAGMA user_version`, transactional first migration) and a configurable database path.
- [x] Keep no resume/replay API in this milestone; document that restart drops live games and chat unless replay is added later.

### P5.3 Tests

- [x] Memory and SQLite implementations pass the same contract tests.
- [x] Pagination/order/id tie-break tests.
- [x] Concurrent append sequence test.
- [x] Store failure propagates as typed core/storage error without corrupting live game state.

## P6 — Simulator facade, MCP adapter, and CLI

Goal: run the local stdio MCP server over the simulator services.

### P6.1 `agent-knights-simulator` facade

- [x] Add `Simulator`/builder that constructs shared token verifier, timeline, store, `GameService`, and `ThoughtService`.
- [x] Configure signing secret/issuer/TTL, store path or in-memory mode, card catalog path, default `message_timeout_ms`.
- [x] Expose typed accessors to `GameService` and `ThoughtService`; provide `shutdown()` for live game threads.
- [x] Treat controller-driven games as asynchronous service state; do not add batch `run_game` semantics.
- [x] Tests: construct simulator with memory and SQLite stores; create game, access services, shutdown cleanly.

### P6.2 `agent-knights-mcp` adapter

- [x] Build rmcp stdio server with adapter-owned request/response DTOs and JSON schemas.
- [x] Implement exactly the v1 tool set from the PRD:
    - `create_game`
    - `list_games`
    - `get_game`
    - `get_game_state`
    - `get_game_history`
    - `get_game_messages`
    - `get_game_actions`
    - `record_thought`
    - `get_thoughts`
    - `send_game_message`
    - `pass_game_message_priority`
    - `get_game_updates`
    - `submit_game_action`
- [x] Map tool inputs to handles/core calls exactly as in the PRD table; map core errors to MCP errors.
- [x] `get_game_updates` bounds `subscribe_updates` with adapter-level `timeout_ms`; timeout returns an empty batch with unchanged cursor.
- [x] Do not expose calls for deferred features (`validate_deck`, `run_simulation`, `get_legal_actions`, etc.).
- [x] Adapter tests: DTO/schema serialization, each tool happy path against a test simulator, timeout behavior, wrong-token/role errors, pagination parameters.

### P6.3 CLI bin

- [x] Implement `bins/agent-knights-simulator`:
    - default mode serves MCP over stdio;
    - keep stdout clean for protocol; send logs to stderr;
    - add `sync-cards` mode ported from `mtg-mcp`;
    - read config from env/flags (signing secret, store path, cards path, defaults).
- [x] Compose `Simulator` + MCP adapter only in the bin.
- [x] Smoke test that the binary starts, answers MCP initialize/tools/list, and exits cleanly on stdin close.

## P7 — End-to-end validation

Goal: prove the v1 vertical slice works with multiple controller contexts and respects seat privacy.

### P7.1 In-process integration

- [x] Integration test creates a 2-4 seat game with fixture decks and drives each seat through `GameHandle`/`SeatHandle` until completion or a bounded turn limit.
- [x] Exercise at least one non-priority action kind plus priority/pass, a message round with pass, a timeout auto-pass, and a recorded thought appearing in history.
- [x] Verify spectators see full state/history while public and seats see filtered data.

### P7.2 MCP process integration

- [x] Test client spawns the simulator bin over stdio and calls the 13 tools in a short game flow.
- [x] Verify `create_game` tokens work for their intended roles and fail for cross-role/cross-game use.
- [x] Verify `get_game_updates` timeout returns unchanged cursor and a new event is delivered on the next call.

### P7.3 Manual multi-agent smoke

- [x] Document the local Zed setup in `bins/agent-knights-simulator/README.md`: allow-list the new MCP tools, parent creates game, spawns subagents each given only its seat token, spectator/admin tokens kept by parent.
- [x] Run an optional manual 4-seat game in Zed for a few turns; the automated 4-seat in-process and 4-seat stdio MCP process tests cover turn routing, timeouts, chat, and privacy.
    - Ran 2026-12-19 with a parent thread plus 4 seat-token-only subagents (max_turns 5, Wastes decks); all seats played to the turn limit on the real catalog (no tool errors), spectator/admin saw full state and all thoughts while public/seat views stayed filtered, and a follow-up 2-seat game exercised a message round with a live timeout auto-pass.
    - Follow-up live-game QA fixes (see `tweaks-public-history-lag-and-table-talk.md`): mid-turn history emission + per-turn event cursor reset, first-class `message_priority` prompts and `message_pending` action state, server-opened table-talk windows (`table_talk` setup mode), journal noise filtering + turn-plan guidance, and engine-side auto-pass/auto-combat/forced-color shortcuts. Server-bound token flags were later removed in favor of explicit per-call `seat_token`/`token` arguments.

### V1 exit criteria

- Workspace builds and tests pass.
- Controller-driven games advance through all decision kinds over MCP stdio.
- Seat tokens cannot read other seats' hidden state or submit their actions; spectator/admin views work; no public leaks.
- Message priority rounds and deadlines work independently of game actions.
- Thoughts are seat-private and visible in game history only per role.
- No batch simulation, built-in policy seats, deck-validation tool, or MCP leakage into core.

## P8 — Replay and resume

Goal: restore live games after server restart from persisted setup plus the committed action log using deterministic replay, with a configured signing secret so existing tokens remain valid.

### P8.1 Persistence for resume

- [x] Extend `GameStore` and both store implementations with ordered read access to the committed game-action log; define the commit boundary so the log contains only actions applied by the engine (handle crash between commit and engine apply).
- [x] Update persisted game metadata as the game progresses (turn, phase, status, outcome, error, updated_at) so `get_game` and `list_games` reflect persisted games; merge live and persisted records in `list_games` without duplicates.
- [x] Persist the resolved engine seed and all setup inputs needed for deterministic replay (decks, names, seed, max_turns, message timeout); document card-catalog/code version assumptions for replay.
- [x] Require/configure a persistent JWT signing secret when persistence is enabled; document that the ephemeral secret invalidates tokens on restart.
- [x] Restore persisted messages, thoughts, and timeline reads on startup; document that in-flight message rounds/timers and the update log are dropped and clients resync via state/history/updates.

### P8.2 Replay engine driver

- [x] Add an engine resume path (`EngineDriver` spawn-resume or equivalent) that starts from `EngineSetup`, feeds recorded action payloads in order without surfacing intermediate decisions or side effects, and stops at the first unresolved pending decision.
- [x] Avoid duplicate timeline/thought/message writes during replay: load persisted history into the read path and append only after the last persisted event, or dedupe by action/event identity.
- [x] Verify Ironsmith determinism with fixed seed and identical setup using tests that compare live-play state/history/pending action against replayed state.
- [x] Define typed errors for replay divergence/failure (invalid log, engine mismatch, exhausted log while decisions remain).

### P8.3 Resume service and MCP/Core API

- [x] Add async `GameService::resume_game(game_id)` that loads `GameRecord` plus the action log, rebuilds the runtime, replays to the pending decision, registers the live `Game`, and returns the handle/status; tokens are reused or reissued through the configured signer.
- [x] Add `resume_game` MCP tool and persisted `list_games`/`get_game` behavior; for local stdio the host is trusted to resume.
- [x] Reset/epoch update cursors and stale pending `action_id`s on resume so old clients resync cleanly.
- [x] Tests: mid-game resume matches pre-restart state/history/messages/thoughts/pending action; no duplicate timeline entries; tokens stay valid across restart with configured secret; persisted games appear in metadata/list; replay failures map to typed errors.

### P8.4 Async resume progress (follow-up)

- [x] Start persisted-game resume in a background job: `resume_game` returns immediately with `ResumeStatus` (`state`, `phase`, `replayed_actions`, `total_actions`, `progress_percent`, `message`, and tokens/metadata once `ready`); live games return `Ready` synchronously.
- [x] Add `GameService::resume_status(game_id)` and MCP `get_resume_status`; polling the same job is idempotent.
- [x] Emit `EngineEvent::ReplayProgress { replayed, total }` from both engine drivers and drive job progress through a callback; phases are `preparing_setup`, `loading_action_log`, `replaying`, `ready`, `failed`.
- [x] Batch catalog loading in `prepare_engine_setup` (parse all resolved decks, call `CardCatalog::ensure_cards` once) so resume/create no longer scans the real ~200MB catalog once per seat.
- [x] Tests: replay progress events, resume status/progress fields, async MCP polling, failure status persistence.

### P8.5 Live-game pacing and table-talk improvements (QA follow-up)

- [x] Persist `PriorityPromptPolicy` in `GameSetup` (`Legacy` default for existing records, `SkipEmptyStackPasses` for new games) so prompt-skipping changes keep old action logs replayable.
- [x] Under `SkipEmptyStackPasses`, auto-pass non-active seats on empty-stack priority windows outside combat/ending, collapse identical consecutive empty-stack prompts after that seat passed, and filter priority offers outside `ctx.payment_proven_actions` when proofs are provided.
- [x] Surface optional `message` in significant pending-action `submission_template` and `next_step` guidance. (Superseded in round 2: `submit_game_action.message` was removed; table talk uses `send_game_message` only.)
- [x] Frame table talk as politics in the embedded seat prompt and server instructions (threat calls, truces, proportional retaliation, asking for answers, bluff/deny; 1–2 sentences ~15–25 words tied to the board).
- [x] Carry `MessageRoundTrigger` and last two `recent_messages` in `message_priority` updates and `message_pending` responses; `next_step` quotes the latest post.
- [x] Tests: skip-policy replay determinism, non-active skip predicate, old setup policy default, message template/recent-context assertions.

P8 implementation notes:

- Commit boundary: `Game::submit_game_action` parses the submission against the pending action, appends the committed action record, then replies to the engine; metadata is persisted after the lock releases. A crash between append and engine reply/apply is safe because replay re-consumes the log through the same typed parser.
- Resolved setups are stored at creation time as canonical decklist text (`ResolvedDeck::to_decklist`) plus names, seed, max turns, message timeout, and table-talk mode, so resume never touches the network. Replay assumes an unchanged card catalog and engine/code version.
- Both engine drivers treat an empty replay log as replay mode: events, turn completions, and finish events are suppressed until the first live decision so persisted history is never re-appended.
- `Game::shutdown` keeps the persisted record `Running` (aborts only the in-memory runtime) so restarts can resume; replay divergence/unused-action failures are deterministic and persist the record `Aborted` with the typed error.
- Resumed games issue a fresh 32-bit update-cursor epoch in the high bits, so any pre-restart cursor (including one numerically equal to the fresh log's latest) bootstrap-resyncs; replayed decisions get new `GameActionId`s.
- Tests: `agent-knights-mtg/tests/engine_bridge.rs` (fake + Ironsmith replay/determinism/divergence/progress), `agent-knights-simulator/tests/p8_resume.rs` (mid-game async resume status, live resume, terminal/unknown/divergence failures), `bins/agent-knights-simulator/tests/mcp_resume.rs` (stdio process restart with shared store and resume polling).

Round 2 QA follow-up (landed on the P9 branch):

- Removed the unused `submit_game_action.message` field and `message`/`message_error` response fields; table talk goes only through `send_game_message` (prompts, MCP DTOs, READMEs, and tests updated).
- Added `PassUntil` (`phase_end | turn_end | next_stack_change`) to core payloads, MCP requests, and persistence DTOs; the engine bridge stores a per-seat auto-pass window that expires on phase/turn/stack changes.
- Under `SkipEmptyStackPasses`, non-active empty-stack seats are skipped in all combat/ending sub-steps except declare-blockers and end-step windows; identical empty-stack pass signatures are reused across steps within a turn (no phase in the key), and `AGENT_KNIGHTS_TRACE_PRIORITY=1` logs prompt causes by seat/phase/step/action kinds.
- Completed single-answer auto-resolution across boolean, number, text, objects, options, order, targets, distribution, counters, partition, proliferate, attackers/blockers, and colors decisions (with tests).
- Mechanical cost steps (`ManaPayment` and hybrid/Phyrexian pip `Options` prompts starting "Choose how to pay pip") are marked non-significant; attached thoughts are dropped and prompts tell agents not to journal cost bookkeeping.

## P9 — Spectator/admin web adapter and frontend

Goal: browser UI to watch and administer games: spectators are read-only, while an admin token unlocks full view plus admin controls.

### P9.1 Core and admin support

- [x] Add admin operations needed by the UI on `AdminHandle`: `end_game` and clear message priority round (resume is backed by P8 through the simulator).
- [x] Provide a spectator/admin live update feed (viewer update stream or long-poll method) or adapter polling over state/history/messages; define update events for non-seat viewers.
- [x] Include persisted and resumed games in the browser game list via P8.

### P9.2 `agent-knights-web` HTTP/SSE adapter

- [x] Build HTTP/JSON server over simulator services with routes for games list/metadata, state, history, messages, thoughts (role-filtered), admin actions, resume, and live updates/SSE.
- [x] Accept seat/spectator/admin tokens via bearer/query/cookie links; infer role from token claims; gate admin routes on admin role; public routes expose only public views.
- [x] Serve built frontend static assets; map core errors, pagination parameters, and CORS/config.
- [x] Tests: auth/role matrix, pagination, admin action enforcement, update/SSE behavior, static asset smoke.

### P9.3 Frontend UI

- [x] Game list and game view: board/permanents, stack, combat, life totals, zones, full spectator/admin hands/libraries/face-down state, history timeline, message board, pending actions, and thoughts per role.
- [x] Spectator view is strictly read-only; admin controls cover end game, clear message round, resume persisted game, and admin session/token handling.
- [x] Live updates via SSE or polling; token entry/links without leaking the admin token; clear read-only vs admin indicators.
- [x] Bundle/build frontend served by the web adapter; smoke-test spectator and admin flows.

P9 implementation notes:

- `Game::admin_end_game`/`admin_clear_message_round` back `AdminHandle::end_game` and `clear_message_priority_round`; end emits `MessageRoundClosed` + `GameFinished` updates and persists the aborted metadata, clear emits `MessageRoundClosed`.
- `agent-knights-web` serves JSON routes for `/api/games`, metadata, `/viewer`, `/state`, `/history`, `/messages`, `/actions` (seat-only), `/thoughts` (seat-only), admin `/admin/end` + `/admin/clear-message-round`, and `/resume` GET/POST (admin-only progress/token polling). Tokens resolve from query, `Authorization: Bearer`, or `ak_token` cookie; roles come from JWT claims; CORS allows GET/POST with authorization/content-type headers.
- Live browser feed is SSE `/api/games/{game_id}/events`: the adapter polls metadata/state/messages every 500 ms and emits `update` events with keepalive comments instead of introducing a non-seat update log.
- Simulator CLI `web` mode serves the adapter on `--web-addr` / `AGENT_KNIGHTS_WEB_ADDR` (default `127.0.0.1:8787`) using the same config flags as the MCP server.
- Frontend is the designed React 19 + TypeScript + Vite 8 + Mantine 9 client in `crates/simulator/adapters/agent-knights-web/client/` (matching the `the_peoples_edh_bracket` client stack: Mantine provider/theme, React Router 7 routes, TanStack Query, ky, nuqs): home live-tables list, mobile-first/wide Commander table with thoughts/history/talk/stack/card/zone/pending/admin sheets, create-game handoff, and admin login. `client/dist/` is embedded via `rust_embed` in `src/assets.rs` with SPA fallback; unknown `/api/*` paths stay 404; `client/dist` is gitignored and built with `pnpm build`.
- Browser-facing adapter additions for the UI: HttpOnly spectator watch cookie (`POST /api/games/{id}/watch`), admin Argon2id login/session cookies seeded from `AK_ADMIN_USERNAME`/`AK_ADMIN_PASSWORD_HASH` (`AK_ADMIN_PASSWORD` dev fallback) with `X-AK-Admin` CSRF header on session mutations, admin `POST /api/games` + `/admin/handoff`, `GET /api/cards/{name}` from the card catalog, `live`/`seat_lives` fields on game list/detail, and state object DTOs with `attached_to`/`attachments`, concise `buffs`, and `command_tax` for attachment stacks, the card modal, and the command-zone Tax badge.
- Tests: `crates/simulator/adapters/agent-knights-web/tests/p9_web.rs` covers static assets/CORS, role/privacy matrix across state/history/messages/actions/thoughts, pagination, admin control enforcement, SSE streaming, and persisted-game resume progress with fresh tokens.

P9.4 QA follow-up (landed on the p9.4 branch):

- Added compact stateless seat handles (`SeatHandleToken`, `ak1.<base32 game>.<seat>.<base36 exp>.<tag>`, HMAC-SHA256 tagged) accepted anywhere a seat `Token`/`SeatToken` is verified; `CreatedGame`/`GameTokens` and MCP/web create/resume/handoff responses now include `seat_handles` alongside `seat_tokens`. Only a seat handle is needed for seat tools (`game_id` is inferred), handles are trimmed/accept `Bearer `, invalid credentials return actionable hints, and thoughts/messages reject `ak1.` handles.
- Added `SimulatorRevision::QaFixesV1` (current) with replay-safe QA fixes: decisions addressed to eliminated/left seats auto-resolve without pending actions; object candidates whose objects are gone or owned by a departed player are filtered; repeated identical optional triggers reuse the first answer without re-prompting/journaling; non-active seats skip priority during an active-player multi-trigger stack batch; auto-resolved declare-blockers emits a public `DeclareBlockersAutoResolved` history event; `pass_until: next_stack_change` now expires only on a new stack object or turn end (existing trigger resolutions no longer re-wake the seat).
- Updated embedded prompts/tool docs to explain short seat handles, `pass_until` applying only to priority windows (never mandatory declarations), `next_stack_change` semantics, and the auto-resolved blockers history note. Added tests for handle issue/verify/expiry/tamper/leak/scope, eliminated-seat auto-resolution, auto-resolved blocker events, and repeated optional-trigger answer reuse.

P9.3 remote MCP follow-up (landed on the p9.3 branch):

- `agent-knights-mcp` exposes `AgentKnightsMcpServer::streamable_http(config)` backed by rmcp's Streamable HTTP server; the simulator CLI mounts it at `/mcp` in both `web` and `all` modes over the same `GameService`/`ThoughtService` as the web adapter.
- Host validation is configured by `--mcp-allowed-hosts` / `AGENT_KNIGHTS_MCP_ALLOWED_HOSTS` (default loopback plus `agentknights.btarr.xyz`); the deployed `agent_knights.service` serves `https://agentknights.btarr.xyz/mcp` through the existing SSE-safe nginx proxy. Tokens remain explicit per tool call and are never bound to the transport session.
- Integration test `bins/agent-knights-simulator/tests/http_mcp.rs` drives initialize, `tools/list`, `tools/call create_game`/`get_game` over `/mcp` and verifies the created game is visible to the web adapter.

P9 deployment follow-up (landed on the P10 branch):

- Hosted deployment wired in `public/services/btarr.xyz`: `agent_knights.service` runs `/opt/agent_knights/bin/agent_knights web` as `svc` with `.env` and data under `/opt/agent_knights`; Ansible playbook creates directories, writes `AGENT_KNIGHTS_SIGNING_SECRET`/`AK_ADMIN_USERNAME`/`AK_ADMIN_PASSWORD_HASH`, installs the unit, and schedules daily `sync-cards`; nginx adds `agentknights.btarr.xyz` with SSE-safe proxying to `127.0.0.1:8787`; `.github/workflows/agent_knights.yml` builds the Vite client + release server and deploys to the droplet; `dispatch_workflows.yml` invokes it on `agent-knights` changes; droplet bumped from `s-1vcpu-2gb` to `s-2vcpu-4gb`. Infrastructure changes are prepared but not applied until the live game maintenance window allows rebuilding/restarting the process.

P9.6 MCP HTTP auth gate (landed on the p9.6/auth branch):

- `web`/`all` modes require `AGENT_KNIGHTS_MCP_API_KEY` (`--mcp-api-key`). Admin MCP tools (`create_game`, `resume_game`, `get_resume_status`) take an `AdminAuthContext` extractor that reads the Streamable HTTP request's `Authorization: Bearer <key>` (constant-time compare) and rejects missing/invalid keys; non-admin tools and local stdio callers are unaffected. The admin check lives in the MCP adapter tool handlers rather than transport/CLI string matching, so new admin tools opt in explicitly via the same extractor. Deployment threads `AGENT_KNIGHTS_MCP_API_KEY` through the prod environment secret, Ansible `.env`, and the service `.env`.

P9.5 hosted Postgres store (landed on the p9.5 branch):

- `agent-knights-store` adds `PostgresStore::connect(database_url).await` backed by an async `sqlx::PgPool` (8 connections by default); it implements `GameStore`, `GameTimeline`, `MessageStore`, and `ThoughtStore` with the same tables/DTOs as SQLite. Postgres migrations (`migrations/postgres/0001`–`0003`) are embedded and applied under a session advisory lock with versions tracked in `schema_migrations`; per-game timeline `seq` assignment uses `pg_advisory_xact_lock(hashtext(game_id))`. Shared timestamp/ID/row helpers moved to a private `common` module used by both stores.
- Store/timeline traits (`GameStore`, `GameTimeline`, `MessageStore`, `ThoughtStore`) are async (`async_trait`). SQLite keeps `rusqlite` but wraps each operation in `tokio::task::spawn_blocking` so disk I/O does not block Tokio workers; Postgres uses `sqlx` natively. Game/thoughts/simulator service methods that touch storage are async, `Game` uses async locks for submit/message serialization and never holds a `parking_lot` guard across an await, and the engine decision flow awaits validation on `spawn_blocking` before committing the action asynchronously and acknowledging the engine. `Simulator::from_config`/`with_engine_driver` are async to connect the pool.
- `StoreConfig::Postgres(String)` wires the store into the simulator facade; the CLI adds `--database-url` / `AGENT_KNIGHTS_DATABASE_URL` with precedence Postgres > SQLite `--store-path` > memory, and requires a signing secret for any persistent store (including Postgres). Store contract, reconnect/migration-idempotency, and concurrent-append tests run against Postgres when `AGENT_KNIGHTS_TEST_DATABASE_URL` is set.
- Deployment: `ansible/playbooks/services/postgres.yml` creates the `agent_knights` role/database; `AGENT_KNIGHTS_PG_PASSWORD` is threaded through `group_vars/all.yml`, `ansible/.env.example`, `.github/workflows/btarr_xyz.yml`, and the `agent_knights` playbook writes `DATABASE_URL=postgresql://agent_knights:...@127.0.0.1:5432/agent_knights` in `/opt/agent_knights/.env`. SQLite remains available for local/single-host use.
- P14 prerequisite: a shared networked storage backend now exists; the remaining P14 work is the shared game index/ownership routing and idempotency, not persistence.

## P10 — Recording artifacts

Goal: produce immutable game recordings for production without coupling production to live game state.

### P10.1 `agent-knights-artifacts`

- [ ] Define versioned schemas for recording metadata, recording events, snapshots, episode script, and animation timeline.
- [ ] Include explicit visibility/audience fields on recorded events and commentary.
- [ ] Decide and document serialization format (JSONL/JSON) with version headers and round-trip tests.

### P10.2 Simulator recorder

- [ ] Subscribe/observe game events, political messages, timeline entries, and snapshots; write recording artifacts in the documented layout.
- [ ] Include authoritative game events and public/political messages with visibility flags.
- [ ] Never auto-export private agent thoughts; only explicitly published audience-facing commentary may enter production source material. Add a publish-commentary operation separately if/when commentary is implemented.
- [ ] Add snapshot emission at configured boundaries (turn/rotation changes or explicit triggers).
- [ ] Tests: recording includes expected events/messages and excludes private thoughts; artifact storage/load round-trip.

## P11 — Producer

Goal: transform recordings into episode scripts and animation timelines.

### P11.1 Stage crates

- [ ] `agent-knights-narrative`: analyze a recording into narrative analysis artifact (key moments, conflicts, alliances, combos, character behavior).
- [ ] `agent-knights-story`: select moments, structure episode, generate script/dialogue; deterministic inputs/outputs around model calls where possible.
- [ ] `agent-knights-director`: convert script/scenes into semantic animation procedures (`play_card`, `react_to_opponent`, `consider_decision`, `gesture`, `speak`, `inspect_card`, etc.).
- [ ] `agent-knights-timeline-compiler`: compile directions into a deterministic executable animation timeline artifact.

### P11.2 Producer facade and CLI

- [ ] `agent-knights-producer` orchestrates stages over artifacts only; never reads live simulator state and never talks to Blender.
- [ ] Add `bins/agent-knights-producer` CLI with stage selection and artifact input/output paths.
- [ ] Tests use fixture recordings; validate stage outputs against artifact schemas and a golden timeline where practical.

## P12 — Renderer and parent workflow

Goal: execute timelines through Blender/FFmpeg and compose the full workflow.

### P12.1 Renderer facade

- [ ] `agent-knights-renderer` consumes timeline/audio artifacts and exposes a typed render interface.
- [ ] Define backend trait and mock backend for tests.

### P12.2 Backends

- [ ] `agent-knights-blender`: typed integration for scene setup, character/prop instantiation, procedure execution, and frame rendering.
- [ ] `agent-knights-ffmpeg`: audio/video assembly.
- [ ] Keep Blender as an execution backend; no story/editorial logic here.

### P12.3 CLIs

- [ ] Implement `bins/agent-knights-renderer`.
- [ ] Implement parent `bins/agent-knights` composing simulator, producer, and renderer workflows.
- [ ] Smoke-test renderer facade with mock backend; add real Blender integration test when environment is available.

## P13 — Deferred and hardening

Tracked follow-ups once v1 is playable:

- [ ] Remaining admin operations over `AdminHandle` beyond P9 controls (state edits, moderation, round-clearing extras).
- [ ] Admin token mint/revoke/denylist and signing key rotation.
- [ ] Replay/resume hardening beyond P8 (periodic engine snapshots/checkpoints, async resume jobs with `get_resume_job`, long-running resume progress).
- [x] Hosted HTTPS/Streamable HTTP MCP transport at `/mcp` (deployed behind nginx TLS; explicit per-tool tokens).
- [ ] SSE/WebSocket push bridging `UpdateStream`; see P14 for multi-node sticky single-owner routing.
- [ ] Private messages/whispers, editing/deletion/moderation, rate limiting, attachments.
- [x] Pending-action deadline timer (`action_timeout_ms`, default 120s; `0` disables) with deterministic fallback auto-submission and `expires_at` on pending actions; message reply default raised to 60s.
- [ ] `validate_deck` convenience tool only if clients need preflight validation independent of `create_game`.
- [ ] Diagnostics/observability tooling if needed.

## P14 — Multi-node hosted deployment (deferred)

Goal: scale a hosted deployment past one node without replicating live game state. Design is fixed in the PRD as **sticky single-owner routing**; implementation waits until the HTTPS adapter and shared store exist.

- [x] Prerequisite: shared/networked storage backend implementing game setup, action log, thoughts, and history/timeline (Postgres landed in P9.5); keep SQLite for local/single-host.
- [ ] Game index traits and owner-node routing on top of the Postgres store.
- [ ] Add a shared game index (`game_id -> owner_node, status, public metadata`) and route `list_games`/`get_game` metadata from it.
- [ ] Add ownership claim/lease with heartbeat and node draining; owner-only serving of live `Game`s; non-owner nodes return redirect/owner hint or proxy.
- [ ] Route all game-scoped operations by `game_id` to the owner (state, history, messages, game actions, updates, thoughts); share the JWT signing secret across nodes.
- [ ] Make `submit_game_action` and message posts idempotent per submitter/action for route retries and lease handoff.
- [ ] Scope update cursors by owner generation/epoch; define suspended/interrupted status on lease loss; tie live-game recovery to P8 `resume_game` replay on a new owner (no live migration).
- [ ] Keep local stdio MCP single-process; multi-node applies only to the hosted HTTPS adapter.
- [ ] Non-goals: live-state replication, distributed game loop/consensus, sharding one game across nodes.

## Implementation notes and decisions to normalize

- Storage trait placement: this plan defines storage/timeline traits in `agent-knights-core` so `agent-knights-game` and `agent-knights-thoughts` depend on contracts, while `agent-knights-store` alone implements concrete storage. This keeps the PRD dependency rules intact.
- Simulator facade: the PRD layout comment mentions `create_game/run_game/get_game_state`; v1 implements these through `GameService`/handles with no batch `run_game`. Update the PRD comment when touching it.
- Shared timeline: `GameService` and `ThoughtService` must receive the same timeline instance (wired by `Simulator`) but remain independent crates.
- Adapter serialization: core domain types stay transport-free; MCP DTOs and wire shapes live in `agent-knights-mcp`, and store row formats live in `agent-knights-store`. MCP tool results are TOON-encoded via `toon-format`; MCP JSON-RPC envelopes, request arguments, and JSON Schemas remain JSON per protocol.
- Storage drivers: traits are async. Postgres uses `sqlx::PgPool`; SQLite keeps `rusqlite` wrapped in `tokio::task::spawn_blocking` (single local file, simple migration/tests). SQLite remains local/single-host; Postgres serves the hosted deployment and is the basis for P14 multi-node work.
- Bug fix (post-P9): engine-rejected agent actions are recoverable instead of aborting the game. `agent-knights-core` defines typed `ActionRejection` / `InvalidAttackersReason` + `CoreError::ActionRejected`; the engine bridge validates attacker/blocker declarations against a cloned game state with Ironsmith's own declaration rules and returns `DecisionVerdict::Rejected` while keeping the pending decision open; `Game::submit_game_action` uses a two-phase engine commit so rejected actions are never appended to `game_actions` and the pending action stays retryable. MCP exposes the rejection reason with the unchanged pending action's retry choices and only journals the thought after acceptance. Real engine/storage/replay faults still abort.
- Replay compatibility (post-P9): persisted action logs record `SimulatorRevision` (`LegacyV1`/`SkipPolicyV1`/`AutoResolveV1`/`BoundedMenuV1`) and prompt policy per committed action (store schema v3), and replay switches bridge behavior profiles per action segment. Unversioned legacy logs resolve via explicit `simulator_revision_segments` setup overrides or the pre-versioning cutoff schedule (`49858c9` 02:15:18Z, `9ca11ce` 03:26:38Z); unknown revisions return `CoreError::GameNotReplayable`. `resume_game` also recovers legacy engine-`ResponseError` aborts by deleting the trailing rejected action and post-abort timeline/thought entries before replay. Note: replay divergence at the old action 176 was caused by `9ca11ce` unconditional single-answer auto-resolution; e774's post-resume actions ran with Legacy policy because its stored setup had no `priority_prompt_policy`, and replay now matches that.
- Async game creation (post-P9): `create_game` no longer blocks on deck resolution, catalog loading, validation, or engine startup. `GameService::start_create_game` assigns a `game_id` up front, runs creation in a background job, and returns `CreateStatus` (`creating | ready | failed`; phases `resolving_decks | loading_cards | validating_decks | starting_engine | ready | failed`; `progress_percent`; `message`); `create_status(game_id)` polls the job (or returns `Ready` with fresh tokens for a live game). MCP adds admin tool `get_create_status`; web adds `GET /api/games/{game_id}/creation`; the `/create` page polls progress and shows the handoff panel when ready. The synchronous `GameService::create_game` remains as a wrapper for direct callers/tests, and `prepare_engine_setup_with_progress` supplies `SetupProgress` phases without changing legacy callers.
- Action timers and message pacing (post-P9): message timeout default raised to 60s per responder; pending game actions carry `expires_at` (`action_timeout_ms`, default 120s; zero disables) and on expiry auto-submit `PendingGameAction::default_submission()` (priority pass / decline optional / minimal legal choice) through the normal validation, commit, and action-log path so replay stays deterministic. MCP prompts and `next_step` explain both deadlines.
- Bounded priority menu (post-P9): profile of live e774 replay showed a 14.6s exact priority-menu computation at R4T1 first main (payment-proof search for unaffordable options; presentation pass was only 1.2ms). `SimulatorRevision::BoundedMenuV1` is now `CURRENT`: it enables Ironsmith's `set_priority_analysis_bounded(true)` with a 128-unit proof budget for current games, syncing the engine thread-local policy from the active revision before the first decision, after every consumed replay action, and at live handoff. Older revisions replay with exact menus so legacy index-based logs remain deterministic; new logs record `bounded_menu_v1` and replay under the same bounded policy. `SimulatorRevision` now has four labels (`legacy_v1`, `skip_policy_v1`, `auto_resolve_v1`, `bounded_menu_v1`) and store DTOs round-trip the new variant.
