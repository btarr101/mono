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
| P8        | Recording artifacts                                  | `agent-knights-artifacts`, simulator recorder                                  | P3, P5     |
| P9        | Producer stages                                      | `agent-knights-producer`, stage crates                                         | P8         |
| P10       | Renderer and backends                                | `agent-knights-renderer`, blender/ffmpeg crates                                | P9         |
| P11       | Deferred hardening and hosted transport              | follow-ups                                                                     | P6+        |
| P12       | Multi-node sticky single-owner deployment (deferred) | hosted adapter, shared store/index                                             | P5, P11    |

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
    P3 --> P8
    P5 --> P8
    P8 --> P9
    P9 --> P10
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
- [x] Implement SQLite store via `rusqlite` (sync traits; `sqlx` is async-only and would need a worker-thread bridge):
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

- [ ] Add `Simulator`/builder that constructs shared token verifier, timeline, store, `GameService`, and `ThoughtService`.
- [ ] Configure signing secret/issuer/TTL, store path or in-memory mode, card catalog path, default `message_timeout_ms`.
- [ ] Expose typed accessors to `GameService` and `ThoughtService`; provide `shutdown()` for live game threads.
- [ ] Treat controller-driven games as asynchronous service state; do not add batch `run_game` semantics.
- [ ] Tests: construct simulator with memory and SQLite stores; create game, access services, shutdown cleanly.

### P6.2 `agent-knights-mcp` adapter

- [ ] Build rmcp stdio server with adapter-owned request/response DTOs and JSON schemas.
- [ ] Implement exactly the v1 tool set from the PRD:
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
- [ ] Map tool inputs to handles/core calls exactly as in the PRD table; map core errors to MCP errors.
- [ ] `get_game_updates` bounds `subscribe_updates` with adapter-level `timeout_ms`; timeout returns an empty batch with unchanged cursor.
- [ ] Do not expose calls for deferred features (`validate_deck`, `run_simulation`, `get_legal_actions`, etc.).
- [ ] Adapter tests: DTO/schema serialization, each tool happy path against a test simulator, timeout behavior, wrong-token/role errors, pagination parameters.

### P6.3 CLI bin

- [ ] Implement `bins/agent-knights-simulator`:
    - default mode serves MCP over stdio;
    - keep stdout clean for protocol; send logs to stderr;
    - add `sync-cards` mode ported from `mtg-mcp`;
    - read config from env/flags (signing secret, store path, cards path, defaults).
- [ ] Compose `Simulator` + MCP adapter only in the bin.
- [ ] Smoke test that the binary starts, answers MCP initialize/tools/list, and exits cleanly on stdin close.

## P7 — End-to-end validation

Goal: prove the v1 vertical slice works with multiple controller contexts and respects seat privacy.

### P7.1 In-process integration

- [ ] Integration test creates a 2-4 seat game with fixture decks and drives each seat through `GameHandle`/`SeatHandle` until completion or a bounded turn limit.
- [ ] Exercise at least one non-priority action kind plus priority/pass, a message round with pass, a timeout auto-pass, and a recorded thought appearing in history.
- [ ] Verify spectators see full state/history while public and seats see filtered data.

### P7.2 MCP process integration

- [ ] Test client spawns the simulator bin over stdio and calls the 13 tools in a short game flow.
- [ ] Verify `create_game` tokens work for their intended roles and fail for cross-role/cross-game use.
- [ ] Verify `get_game_updates` timeout returns unchanged cursor and a new event is delivered on the next call.

### P7.3 Manual multi-agent smoke

- [ ] Document the local Zed setup: allow-list the new MCP tools, parent creates game, spawns four subagents each given only its seat token, spectator/admin tokens kept by parent.
- [ ] Run a manual 4-seat game for a few turns to confirm turn routing, timeouts, and chat behavior.

### V1 exit criteria

- Workspace builds and tests pass.
- Controller-driven games advance through all decision kinds over MCP stdio.
- Seat tokens cannot read other seats' hidden state or submit their actions; spectator/admin views work; no public leaks.
- Message priority rounds and deadlines work independently of game actions.
- Thoughts are seat-private and visible in game history only per role.
- No batch simulation, built-in policy seats, deck-validation tool, or MCP leakage into core.

## P8 — Recording artifacts

Goal: produce immutable game recordings for production without coupling production to live game state.

### P8.1 `agent-knights-artifacts`

- [ ] Define versioned schemas for recording metadata, recording events, snapshots, episode script, and animation timeline.
- [ ] Include explicit visibility/audience fields on recorded events and commentary.
- [ ] Decide and document serialization format (JSONL/JSON) with version headers and round-trip tests.

### P8.2 Simulator recorder

- [ ] Subscribe/observe game events, political messages, timeline entries, and snapshots; write recording artifacts in the documented layout.
- [ ] Include authoritative game events and public/political messages with visibility flags.
- [ ] Never auto-export private agent thoughts; only explicitly published audience-facing commentary may enter production source material. Add a publish-commentary operation separately if/when commentary is implemented.
- [ ] Add snapshot emission at configured boundaries (turn/rotation changes or explicit triggers).
- [ ] Tests: recording includes expected events/messages and excludes private thoughts; artifact storage/load round-trip.

## P9 — Producer

Goal: transform recordings into episode scripts and animation timelines.

### P9.1 Stage crates

- [ ] `agent-knights-narrative`: analyze a recording into narrative analysis artifact (key moments, conflicts, alliances, combos, character behavior).
- [ ] `agent-knights-story`: select moments, structure episode, generate script/dialogue; deterministic inputs/outputs around model calls where possible.
- [ ] `agent-knights-director`: convert script/scenes into semantic animation procedures (`play_card`, `react_to_opponent`, `consider_decision`, `gesture`, `speak`, `inspect_card`, etc.).
- [ ] `agent-knights-timeline-compiler`: compile directions into a deterministic executable animation timeline artifact.

### P9.2 Producer facade and CLI

- [ ] `agent-knights-producer` orchestrates stages over artifacts only; never reads live simulator state and never talks to Blender.
- [ ] Add `bins/agent-knights-producer` CLI with stage selection and artifact input/output paths.
- [ ] Tests use fixture recordings; validate stage outputs against artifact schemas and a golden timeline where practical.

## P10 — Renderer and parent workflow

Goal: execute timelines through Blender/FFmpeg and compose the full workflow.

### P10.1 Renderer facade

- [ ] `agent-knights-renderer` consumes timeline/audio artifacts and exposes a typed render interface.
- [ ] Define backend trait and mock backend for tests.

### P10.2 Backends

- [ ] `agent-knights-blender`: typed integration for scene setup, character/prop instantiation, procedure execution, and frame rendering.
- [ ] `agent-knights-ffmpeg`: audio/video assembly.
- [ ] Keep Blender as an execution backend; no story/editorial logic here.

### P10.3 CLIs

- [ ] Implement `bins/agent-knights-renderer`.
- [ ] Implement parent `bins/agent-knights` composing simulator, producer, and renderer workflows.
- [ ] Smoke-test renderer facade with mock backend; add real Blender integration test when environment is available.

## P11 — Deferred and hardening

Tracked follow-ups once v1 is playable:

- [ ] `end_game` and admin operations over `AdminHandle` (end game, state edits, moderation, round clearing).
- [ ] Admin token mint/revoke/denylist and signing key rotation.
- [ ] `resume_game` / `get_resume_job` from persisted setup + action log; define replay semantics.
- [ ] Hosted HTTPS/Streamable HTTP transport; SSE/WebSocket push bridging `UpdateStream`. See P12 for multi-node sticky single-owner routing.
- [ ] Private messages/whispers, editing/deletion/moderation, rate limiting, attachments.
- [ ] Message-round timeout tuning beyond per-game `message_timeout_ms`; optional message attachment to actions.
- [ ] `validate_deck` convenience tool only if clients need preflight validation independent of `create_game`.
- [ ] Diagnostics/observability tooling if needed.

## P12 — Multi-node hosted deployment (deferred)

Goal: scale a hosted deployment past one node without replicating live game state. Design is fixed in the PRD as **sticky single-owner routing**; implementation waits until the HTTPS adapter and shared store exist.

- [ ] Prerequisite: shared/networked storage backend implementing game setup, action log, thoughts, history/timeline, and the game index traits (Postgres or equivalent); keep SQLite for local/single-host.
- [ ] Add a shared game index (`game_id -> owner_node, status, public metadata`) and route `list_games`/`get_game` metadata from it.
- [ ] Add ownership claim/lease with heartbeat and node draining; owner-only serving of live `Game`s; non-owner nodes return redirect/owner hint or proxy.
- [ ] Route all game-scoped operations by `game_id` to the owner (state, history, messages, game actions, updates, thoughts); share the JWT signing secret across nodes.
- [ ] Make `submit_game_action` and message posts idempotent per submitter/action for route retries and lease handoff.
- [ ] Scope update cursors by owner generation/epoch; define suspended/interrupted status on lease loss; tie live-game recovery to `resume_game` replay on a new owner (no live migration).
- [ ] Keep local stdio MCP single-process; multi-node applies only to the hosted HTTPS adapter.
- [ ] Non-goals: live-state replication, distributed game loop/consensus, sharding one game across nodes.

## Implementation notes and decisions to normalize

- Storage trait placement: this plan defines storage/timeline traits in `agent-knights-core` so `agent-knights-game` and `agent-knights-thoughts` depend on contracts, while `agent-knights-store` alone implements concrete storage. This keeps the PRD dependency rules intact.
- Simulator facade: the PRD layout comment mentions `create_game/run_game/get_game_state`; v1 implements these through `GameService`/handles with no batch `run_game`. Update the PRD comment when touching it.
- Shared timeline: `GameService` and `ThoughtService` must receive the same timeline instance (wired by `Simulator`) but remain independent crates.
- Adapter serialization: core domain types stay transport-free; MCP DTOs and JSON shapes live in `agent-knights-mcp`, and store row formats live in `agent-knights-store`.
- SQLite driver: the store uses `rusqlite` rather than `sqlx` because the core storage/timeline traits are synchronous; bridging async `sqlx` would add a worker thread and per-call channel round-trips. SQLite is local/single-writer for v1; a shared Postgres store can land later for multi-node deployments (see P12).
