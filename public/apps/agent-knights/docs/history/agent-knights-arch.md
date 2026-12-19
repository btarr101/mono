# agent-knights architecture PRD

Project name: `agent-knights`. Workspace root: `public/apps/agent-knights`.

Draft. Core only: every Commander game is a controller-driven game. Each seat is driven by a human or an agent through the same general game interface. MCP and a browser UI are adapters over that interface, not the interface itself. There is no batch simulation, no built-in policy controller, and no separate deck-validation endpoint.

## Workspace layout (multi-crate, nested by subsystem)

```
public/apps/agent-knights/
  Cargo.toml                            # workspace root
  docs/history/                         # design history (this PRD)
  crates/
    shared/
      agent-knights-core/               # shared domain: ids, typed errors, SeatScope, JWT tokens/claims/verifier, timeline/history contracts
      agent-knights-mtg/                # card catalog, card sync, deck import/parse/validate, ironsmith bridge
      agent-knights-artifacts/          # versioned artifact schemas: recordings, episode scripts, animation timelines, visibility flags
      agent-knights-store/              # concrete persistence (SQLite/file) implementing game/history/thought/artifact storage traits
    simulator/
      agent-knights-simulator/          # Simulator facade/library API: create_game/run_game/get_game_state, recording + snapshot orchestration
      agent-knights-game/               # GameService + handles, engine threads, message rounds, update stream
      agent-knights-thoughts/           # ThoughtService + ThoughtJournal (seat-scoped notes), no dependency on game crate
      adapters/
        agent-knights-mcp/              # MCP stdio adapter: tool DTOs/schemas, token -> handle mapping (game + thought tools)
        agent-knights-web/              # later: HTTP/SSE browser adapter over simulator services
    producer/
      agent-knights-producer/           # Producer facade: orchestrates stages over recordings, emits episode artifacts
      stages/
        agent-knights-narrative/        # Stage A: narrative analysis
        agent-knights-story/            # Stage B: story editor/script
        agent-knights-director/         # Stage C: animation direction (semantic procedures)
        agent-knights-timeline-compiler/# Stage D: deterministic animation timeline
    renderer/
      agent-knights-renderer/           # Renderer facade/interface: executes animation timelines
      backends/
        agent-knights-blender/          # Blender integration backend
        agent-knights-ffmpeg/           # FFmpeg final audio/video assembly
  bins/
    agent-knights/                      # parent application workflow CLI composing simulator/producer/renderer
    agent-knights-simulator/            # standalone Simulator CLI
    agent-knights-producer/             # standalone Producer CLI
    agent-knights-renderer/             # standalone Renderer CLI
```

Workspace members can use nested globs, e.g. `crates/shared/agent-knights-*`, `crates/simulator/agent-knights-*`, `crates/simulator/adapters/agent-knights-*`, `crates/producer/stages/agent-knights-*`, `crates/renderer/backends/agent-knights-*`, and `bins/*`.

Dependency and boundary rules:

- `shared/` crates never depend on subsystem crates. `agent-knights-core` carries shared domain/token/timeline contracts only; `agent-knights-mtg` owns cards/decks/ironsmith; `agent-knights-artifacts` owns versioned data schemas shared across simulator/producer/renderer; `agent-knights-store` implements storage traits.
- Simulator: `agent-knights-game` and `agent-knights-thoughts` remain independent of each other; `agent-knights-simulator` composes game + thoughts + recording orchestration and exposes the reusable Simulator library API. Adapters (`mcp`, later `web`) depend on core + simulator services, never on the concrete store.
- Simulator recordings are artifacts, not live game state: authoritative game events, explicitly published audience-facing commentary, and political messages carry explicit visibility flags. Private thoughts stay in `ThoughtService`/live history and are never automatically exported into episode source material.
- Producer depends on recordings/artifacts only, not on simulator runtime state. Stage crates own narrative analysis, story editing, direction, and timeline compilation; the Producer facade orchestrates them and never talks to Blender directly.
- Renderer depends on timeline/audio artifacts only and owns Blender/FFmpeg backends behind its facade. It contains no story or editorial logic.
- `bins/` are thin composition roots: the parent `agent-knights` bin composes the three subsystem facades into the full workflow, while each subsystem bin offers standalone CLI use.

## Core API (transport-neutral, handle-based)

The core crate is a library-first `GameService` plus per-game/viewer handles. It is not a flat RPC list and has no MCP/JSON-schema/timeout concepts. Authenticating a credential produces a role-specific handle, so capabilities are expressed by which handle you hold rather than a role argument on every call.

Handles and sessions:

- `GameService`
    - `create_game(setup: GameSetup) -> Result<CreatedGame>` — validate decks, create/persist/start the game, return `{ game: GameHandle, seat_tokens, spectator_token, admin_token }`.
    - `games(page: ListGamesRequest) -> Result<GameListPage>` — paginated public metadata summaries (`games`, `total`, `next_offset`), stable newest-first order with game id tie-break.
    - `game(game_id) -> Result<GameHandle>` — look up a game.
- `GameHandle` (cheap clone)
    - `metadata() -> Result<GameMetadata>` — public metadata only.
    - `viewer(token: Option<&Token>) -> Result<Viewer>` — verify an optional credential and return the role handle: `Public`, `Seat(SeatHandle)`, `Spectator(SpectatorHandle)`, or `Admin(AdminHandle)`.
    - `seat(token: &SeatToken) -> Result<SeatHandle>` — convenience for decision/messaging call sites; rejects non-seat tokens with `WrongTokenScope`.
- `Viewer` (`Public | Seat(SeatHandle) | Spectator(SpectatorHandle) | Admin(AdminHandle)`)
    - `state() -> Result<GameStateView>` — role-filtered current board/zone state.
    - `history(page: HistoryPageRequest) -> Result<HistoryPage>` — role-filtered event history.
    - `messages(page: MessagePageRequest) -> Result<MessagePage>` — public message board page plus current `MessageRoundView`.
- `SeatHandle` (seat-scoped session; carries game + inferred seat)
    - `state() -> Result<GameStateView>` — seat view including its own pending game action if any.
    - `get_game_actions() -> Result<GameActionsView>` — immediate read of this seat's current pending game action (`pending` with the full action/choices, `waiting`, or terminal), with no long-poll.
    - `subscribe_updates(after: Option<UpdateCursor>) -> Result<UpdateStream>` — cancellation-driven stream of update batches: public message events, this seat's message-priority prompts, this seat's newly pending game actions, and game-finished events. With `None`, the first batch carries current state/status plus any current pending game action or message priority for the seat without replaying old chat.
    - `send_message(text: String) -> Result<GameMessage>` — append as this seat; starts a message round if idle, or responds if this seat is the current responder.
    - `pass_message_priority() -> Result<MessageRoundView>` — pass when this seat is the current responder.
    - `submit_game_action(action_id: GameActionId, action: GameActionPayload) -> Result<SubmissionOutcome>` — validate/apply a typed action to this seat's pending game action; reject stale or cross-seat replies.

Domain types:

- Identifiers: `GameId`, `SeatId`, `GameActionId`, `MessageId`, `MessageRoundId`, `UpdateCursor`.
- Tokens: `Token` (opaque signed JWT), typed helpers `SeatToken`, `SpectatorToken`, `AdminToken`. Role is a claim in the token, not a server-side record.
- Game actions: `PendingGameAction` (`action_id`, seat, kind, prompt, kind-specific choices/constraints), `GameActionsView` (`pending` / `waiting` / terminal), `GameActionPayload` typed enum covering priority (`action_index`) and every typed action (`Boolean`, `Number`, `Text`, `Objects`, `Options`, `Targets`, `Attackers`, `Blockers`, `Distribution`, `Colors`, `Counters`, `Partition`, `Proliferate`, `ManaPayment`).
- Messaging/update types: `GameMessage`, `MessagePage`, `MessageRoundView` (`round_id`, `current_responder`, `last_message_id`, `expires_at`), `UpdateEvent` (`MessagePosted`, `MessagePriority`, `MessagePriorityExpired`, `MessageRoundClosed`, `GameActionPending`, `GameFinished`), `UpdateBatch` (`cursor`, `events`, `metadata`, `status`), `UpdateStream`.
- Domain views and results: `GameMetadata`, `GameListPage`, `GameStateView` (`Public` / `Seat` / `Full`), `HistoryPage` (`events: Vec<HistoryEvent>`, `total`, `next_offset`, where `HistoryEvent` covers game events and `ThoughtRecorded`), `SubmissionOutcome`.
- Domain errors: `GameNotFound`, `InvalidToken`, `ExpiredToken`, `WrongTokenScope`, `NotYourMessagePriority`, `MessageRoundBusy`, `MessagePriorityExpired`, `NoPendingGameAction`, `StaleGameAction`, `PendingPlayerMismatch`, `InvalidGameAction`, `GameFinished`, etc.

Design constraints for the core:

- Library-first: handles, typed enums, streams, and typed errors. No wire JSON, `serde_json::Value`, MCP request DTOs, or `timeout_ms`. Adapters parse/serialize their own payloads and build transport responses from core views.
- Credentials are resolved when building a `Viewer`/`SeatHandle`; there is no separate public `authenticate` operation. Adapters keep raw tokens and call `viewer`/`seat` as needed.
- Capability enforcement is structural: only `SeatHandle` exposes game-action/message-priority actions; `SpectatorHandle`/`AdminHandle` only expose full read views; `Viewer::Public` exposes public data.
- Core owns event sequencing, cursor assignment, wakeups, message-round state/deadlines, and per-seat filtering (`UpdateStream`). Adapters own transport framing and wait deadlines: MCP bounds the stream wait with `timeout_ms`, browser may stream SSE/WebSocket or poll.

## Tokens (stateless JWT)

Tokens are stateless signed JWTs, verified by the core whenever a `Viewer`/`SeatHandle` is constructed. There is no server-side session table.

Claims:

- `iss`: `mtg-mcp`
- `game_id`: binds the token to one game; a token presented for another game is rejected
- `role`: `seat` | `spectator` | `admin`
- `seat`: required only when `role = seat`
- `iat`, `exp`, `jti` (for expiry and audit/debugging)

Roles/handles:

- **Public (`Viewer::Public`):** public metadata, public board state, public history, public message board.
- **Seat (`SeatHandle`):** that seat's own hand, scoped board state, own private history events, pending game actions and submission for that seat only, message posting/passing for that seat.
- **Spectator (`SpectatorHandle`):** read-only full unredacted game state and complete history, including hidden zones and pending game actions, plus message board read. No send/pass/action/admin actions.
- **Admin (`AdminHandle`):** full unredacted state/history and message board, plus future admin operations (ending a game, state edits, message moderation/round clearing, minting/revoking tokens). An admin acting as a seat must construct that seat's `SeatHandle` with its seat token.

Signing and validation:

- Verify signature and algorithm strictly, plus `exp`, `game_id`, and role/seat consistency. Never trust role or seat values supplied outside the signed claims.
- Signing secret comes from configuration/env for persistence or hosted deployments; an ephemeral per-process secret is acceptable for the local in-memory v1 (tokens die with the process anyway). Rotating the key invalidates existing tokens.
- Stateless tradeoff: no per-token revocation without a denylist. A leaked token stays valid until `exp` or until the game ends/disappears. Short expiries, treating tokens as bearer secrets, and future revocation/admin minting ops are follow-ups.

## Messaging and message priority rounds

- The message board is a per-game append-only public log. Messages are public to all seats, spectators, and public readers; sending requires a `SeatHandle` and records the inferred seat, player name, text, turn/phase, timestamp, and monotonic `message_id`. Length limits/rate limiting and private messages are follow-ups.
- Messages are not game actions and never touch the rules engine. Sending/passing/reading messages never advances the game, never creates or changes the pending `action_id`, and never interferes with `SeatHandle::submit_game_action` or engine priority. The engine thread stays blocked in its current `DecisionMaker` callback while chat happens around it.
- **Message priority round:** to prevent multiple seats responding at once, the board has its own turn-order state machine, separate from MTG priority:
    1. When the board is idle, any seat may call `send_message`. The message is appended immediately and starts a round whose responder is the next seat in seat order after the sender.
    2. Only the current responder may act on the round before its deadline: either `send_message` (append a response, reset the consecutive-pass count, advance the responder to the next seat after them) or `pass_message_priority` (advance without posting).
    3. Seats cycle in seat order. Once every seat has passed consecutively since the last posted message, the round closes (`MessageRoundClosed`) and the board returns to idle; any seat can then start a new round.
    4. Each responder gets a core-owned deadline (`expires_at = now + message_timeout_ms`, default 30000, separate from adapter long-poll timeouts). If they neither send nor pass in time, the core auto-passes them, emits `MessagePriorityExpired { round_id, seat, message_id, expires_at }` to watchers, and advances the responder normally. Late calls return `MessagePriorityExpired`.
    5. A non-responder's `send_message` is rejected (`NotYourMessagePriority`). This is what stops two agents responding to the same message simultaneously: only one seat holds message priority at a time.
- Update events: `MessagePosted` (public message appended; passive info to all seat watchers and readable via `messages`), `MessagePriority` (delivered only to the current responder, carrying `round_id`, `last_message_id`, and `expires_at`), `MessagePriorityExpired`, `MessageRoundClosed`, plus `GameActionPending` (only the pending action's seat) and `GameFinished`.
- Message rounds and rules actions are independent. A seat may simultaneously hold a pending game action and a `MessagePriority` prompt; its update batch carries both events, and it can answer/pass the message round and submit its game action in any order. Passing on a message never passes MTG priority, and vice versa.
- `send_message` is not a game action and action payloads do not require/embed chat. An agent that wants to talk calls `send_message` when it holds message priority; optional message attachment to a game-action submission stays deferred.
- Game finish closes any active message round; further `send_message` returns `GameFinished`. Core-owned deadlines guarantee a stuck responder only absorbs one timeout window and cannot stall the board indefinitely.

## Thoughts service (separate from GameService)

Agent thoughts are a private, append-only scratchpad/notes journal and live in a separate `ThoughtService` with its own API. It does not depend on `GameService` and does not touch game state or the message board, but every recorded thought is also appended to the shared per-game history timeline as a `ThoughtRecorded` event so thoughts appear in game history.

How thoughts are tied to a seat in a game:

- The shared auth/domain layer defines `SeatScope { game_id, seat }` and verifies JWTs. Both services use the same token verifier.
- `ThoughtService` verifies the caller's seat token, extracts `game_id` and `seat` from the signed claims, and keys all thoughts by that `SeatScope`. No lookup in `GameService` is required, and there is no runtime foreign key to the game.
- **Shared history timeline:** each game has a `GameTimeline` (append-only, monotonic sequence) shared infrastructure that `GameService` and `ThoughtService` both append to. Game events go there from the game side; `ThoughtRecorded { thought_id, seat, text, created_at }` entries go there from `ThoughtService`. `Viewer::history` reads this timeline with role filtering, and `ThoughtJournal::entries` reads the same timeline filtered to the seat's thoughts. `ThoughtService` never calls `GameService`.
- The scope is the seat identity for the life of the token: the same seat across reconnects/contexts sees the same journal, while other seats, spectators, admins, and public callers are rejected. The host holding all seat tokens retains the same cooperative-trust caveat as elsewhere.

API:

- `ThoughtService::journal(token: &SeatToken) -> Result<ThoughtJournal>` — verify a seat-role token and return a handle bound to its `(game_id, seat)` scope; rejects spectator/admin/public tokens with `WrongTokenScope`.
- `ThoughtJournal::record(text: String) -> Result<Thought>` — append a thought; returns `Thought { thought_id, game_id, seat, text, created_at }` with a monotonic id scoped to `(game_id, seat)`, and appends the matching `ThoughtRecorded` entry to `GameTimeline`.
- `ThoughtJournal::entries(page: ThoughtPageRequest) -> Result<ThoughtPage>` — read this seat's thoughts at any time from the shared timeline, paged chronologically by `after`/`limit` (`thoughts`, `next`). No long-poll: reads are immediate.
- History visibility: `Viewer::history` includes `ThoughtRecorded` events where allowed by role — a seat sees its own thoughts, spectator/admin full history includes all thoughts, and public history never includes thoughts. `ThoughtJournal::entries` remains private to the owning seat.

## Adapters

- **MCP adapter (v1):** local stdio. Zed launches one process per project; all agent threads and subagents in that project share it. The adapter parses tool arguments into core types, constructs handles via `GameService`/`GameHandle`/`seat`/`viewer`, awaits `SeatHandle::subscribe_updates` with the caller's `timeout_ms`, and serializes domain results. The primary multi-agent setup is a parent thread that creates the game and spawns one subagent per seat, each given only `(game_id, seat_token)`.
- **Browser adapter (P9):** HTTP/JSON endpoints over the same handle API, serving a spectator/admin web frontend over public/spectator/admin views, message board/round state, history, thoughts, and pending game actions. Nested REST routes are natural here (`/games/{id}/state`, `/games/{id}/history`, `/games/{id}/messages`, `/games/{id}/game-action`). Session cookies, URL tokens, or bearer tokens become handles via `viewer`/`seat`. Spectators are read-only by default; an admin token unlocks admin controls (`end_game`, clear message round, resume persisted games). Long-poll works first; SSE/WebSocket bridges live updates.
- **Hosted transport:** Streamable HTTP over HTTPS can be added later for cross-machine, external, or adversarial-isolation play, reusing the same core API and adapters. Stateless JWTs work across instances when the signing key and game state backend are shared.
- Live games are in-memory. Persistence stays SQLite (game setup plus committed game-action log), though resume/replay operations are deferred; stopping or restarting the server drops live games and chat.
- Zed tool approval applies to MCP tool calls; autonomous subagent play needs the `mtg-mcp` tools allow-listed in settings.

## Multi-node deployment (future, sticky single-owner)

Not implemented in v1. Live games are process-local: the `Game` runtime, engine thread, pending action responder, message-round timers, update log, and in-memory game map all live on one node. The chosen scale-out model is **sticky single-owner routing**, not live-state replication.

- **Unit of affinity is the game.** Every live `game_id` is owned by exactly one node at a time. All seats, spectators, admins, thoughts, and updates for that game route to the owner node. A seat is never served by a different node than its game.
- **Shared game index + routing.** A shared index maps `game_id` to `(owner_node, status, public metadata)`. `list_games` and `get_game` metadata can be served from the shared index; live state/history/actions/messages/updates route to the owner. A gateway/L7 router (or the HTTPS adapter) forwards by `game_id`; non-owner nodes return a redirect/owner hint or proxy instead of serving live state.
- **Ownership claim and lease.** Creating a game claims ownership on the creating node. The owner heartbeats a lease in shared storage; a node only serves a live game while its lease is valid. No second node may load or mutate the game while the lease is held. Draining nodes stop accepting new games and finish or suspend existing ones.
- **Stateless token verification.** Nodes share the JWT signing secret so any node can verify tokens and infer role/seat claims without a session store. Token validity is independent of node placement.
- **Shared storage prerequisites.** The hosted deployment needs a network-accessible implementation of the storage traits for game setup, committed game-action log, thoughts, and the shared game index. SQLite stays local/single-host; multi-node needs a shared backend (e.g. Postgres).
- **No live failover.** If an owner dies mid-turn, the game is suspended/marked interrupted, not migrated live. Recovery means `resume_game` from persisted setup + committed action log on a new owner (already deferred); message-round timers and the live update log are owner-local and are not replicated. Cursors are scoped to an owner generation/epoch so a resumed game does not serve stale cursors.
- **Idempotent submissions.** Route retries and lease handoff require `submit_game_action` (already `action_id`-addressed) and message posts to be idempotent per submitter/action, so duplicate requests from a retried connection cannot double-submit.
- **Prerequisite:** the hosted HTTPS/Streamable HTTP adapter. The local stdio MCP server is inherently a single local process and stays that way.
- **Explicit non-goals:** live-state replication, consensus/clustering of the game loop, distributing a single game across nodes, or migrating a running game between nodes without replay/resume.

## Seat privacy and authority

- `GameHandle::metadata()` / `get_game` returns simple public metadata only: `game_id`, status, turn, phase/step, active and priority players, seats/player names, deck names/commanders, pending seat, outcome, error, and timestamps. No hidden state, game-action payloads, or tokens.
- `Viewer::state` filters by role. Public: battlefield, stack, graveyards, exile, command zone, life totals, public counters; no hands or libraries. Seat: that seat's own hand, scoped board state, and its own pending game action if it is that seat's turn. Spectator and admin: full unredacted state including every hand, library (contents/order), face-down objects, all zones, pending game action for any seat (`action_id`, player, full choices), and metadata/seed.
- `Viewer::history` filters by role. Public returns public events; seat adds that seat's private events (for example its own draws) and its own `ThoughtRecorded` entries; spectator and admin return the complete history including private events, game-action submissions, and all thoughts.
- `Viewer::messages` is public board content visible to all roles. `SeatHandle::send_message` and `pass_message_priority` authorize only that seat and enforce message-priority ownership in the core. Spectators/admin cannot post or pass.
- Capability enforcement is structural: only `SeatHandle` exposes game-action/message-priority actions, and it only acts for its inferred seat; spectator/admin/public handles cannot submit actions or messages. An admin acting as a seat constructs that seat's handle.
- `create_game` returns the game handle metadata, one random `SeatToken` per seat, one `SpectatorToken`, and one `AdminToken` to the host. The host keeps the admin token, shares only the owning seat token with each subagent (never the full token map or full `create_game` response in a shared prompt), and can give the spectator token to observers/links. A browser host can embed seat tokens in seat links/sessions, spectator token in watch links, and keep the admin token for an admin session.
- The admin token is a full omniscient capability plus future admin operations; it must never be given to seat agents or spectators. The spectator token is read-only and can be shared with observers, but it exposes all hidden information, so the host should only share it when full visibility is intended.
- Because no-token public metadata/state/history/messages expose no hidden information, knowing the opaque `game_id` is enough to read public data. If even public link access is undesirable, require any valid token; never add private fields to public views.
- Trust caveat: on a shared stdio connection, tokens prevent accidental cross-seat reads and submissions, but whoever holds all tokens (the host) can still cheat. True isolation requires per-seat connections or per-seat credentials on the future HTTPS transport.

## Core game loop

1. A host (parent agent or browser host) creates a game and receives the `game_id`, one `seat_token` per seat, a `spectator_token`, and the `admin_token`. It keeps the admin token, spawns or assigns one agent context per seat giving each only `(game_id, seat_token)`, or distributes browser seat links; spectators receive the spectator token/link.
2. Each seat syncs state with `get_game_state` and (optionally) `get_game_messages`, then loops `get_game_updates` with its cursor and a bounded timeout. Each update returns new message events, its own message-priority prompt (with `expires_at`), its own pending game action if one just appeared, or a terminal result; on timeout the cursor is unchanged. `get_game_actions` reads the current pending game action immediately without waiting.
3. On a `GameActionPending` event (or a `pending` result from `get_game_actions`), the seat reads `get_game_state` for its own board state, optionally posts table talk when it holds message priority, and replies with `submit_game_action` for every action kind, passing its `seat_token`, the `action_id`, and a kind-appropriate `action` payload (priority uses `{ "action_index": n }`).
4. On `MessagePriority` events, the seat either responds with `send_game_message` (which resets the round) or calls `pass_game_message_priority` before `expires_at`, then continues watching. On `MessagePriorityExpired`, it learns that a prompt timed out and the round advanced automatically. On passive `MessagePosted` events, it can update its understanding but cannot post unless the event came with its own `MessagePriority`.
5. Repeat until `get_game_updates` or `get_game_state` reports a terminal game. `get_game` reads metadata/status; `get_game_history` pages the event timeline; spectators read full state/history with their spectator token.

## MCP adapter tools

The MCP adapter is a thin translation layer: tool DTOs and JSON schemas live here, not in the core. Token arguments become handles via `GameService`/`GameHandle`/`seat`/`viewer`, and `timeout_ms` is applied here around `SeatHandle::subscribe_updates`.

| Tool                         | Core handle call                                                         | Inputs                                                                                         | Returns                                                                                                                                                                                                                       |
| ---------------------------- | ------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `create_game`                | `service.create_game(setup)`                                             | `decks`, optional `deck_names`, `player_names`, `base_seed`, `max_turns`, `message_timeout_ms` | `game_id`, metadata, one `seat_token` per seat, one `spectator_token`, and one `admin_token`                                                                                                                                  |
| `list_games`                 | `service.games(page)`                                                    | optional `offset`, `limit` (default 50, max 200)                                               | `GameListPage` (`games`, `total`, `next_offset`)                                                                                                                                                                              |
| `get_game`                   | `service.game(id)?.metadata()`                                           | `game_id`                                                                                      | `GameMetadata`                                                                                                                                                                                                                |
| `get_game_state`             | `game.viewer(token)?.state()`                                            | `game_id`, optional `token` (seat, spectator, or admin JWT)                                    | Tagged state by role: `public` / `seat` / `full` (spectator or admin)                                                                                                                                                         |
| `get_game_history`           | `game.viewer(token)?.history(page)`                                      | `game_id`, optional `token`, optional `offset`, `limit`                                        | `HistoryPage` (`events` including `ThoughtRecorded`, `total`, `next_offset`) filtered by role                                                                                                                                 |
| `get_game_messages`          | `game.viewer(token)?.messages(page)`                                     | `game_id`, optional `token`, optional `after`, `limit`                                         | `MessagePage` (`messages`, `next`, current `MessageRoundView` if any)                                                                                                                                                         |
| `get_game_actions`           | `game.seat(&seat_token)?.get_game_actions()`                             | `game_id`, `seat_token`                                                                        | `GameActionsView`: `pending` with `PendingGameAction`, `waiting`, or terminal                                                                                                                                                 |
| `record_thought`             | `thoughts.journal(&seat_token)?.record(text)`                            | `seat_token`, `text`                                                                           | `Thought` (`thought_id`, `game_id`, `seat`, `text`, `created_at`)                                                                                                                                                             |
| `get_thoughts`               | `thoughts.journal(&seat_token)?.entries(page)`                           | `seat_token`, optional `after`, `limit`                                                        | `ThoughtPage` (`thoughts`, `next`)                                                                                                                                                                                            |
| `send_game_message`          | `game.seat(&seat_token)?.send_message(text)`                             | `game_id`, `seat_token`, `text`                                                                | `GameMessage`                                                                                                                                                                                                                 |
| `pass_game_message_priority` | `game.seat(&seat_token)?.pass_message_priority()`                        | `game_id`, `seat_token`                                                                        | `MessageRoundView` (or closed state)                                                                                                                                                                                          |
| `get_game_updates`           | `game.seat(&seat_token)?.subscribe_updates(cursor)` with adapter timeout | `game_id`, `seat_token`, optional `cursor`, optional `timeout_ms`                              | `UpdateBatch`: `cursor`, `events` (`message`, `message_priority`, `message_priority_expired`, `message_round_closed`, `game_action_pending`, `finished`), `metadata`, `status`; on timeout empty events with unchanged cursor |
| `submit_game_action`         | `game.seat(&seat_token)?.submit_game_action(action_id, action)`          | `game_id`, `seat_token`, `action_id`, `action`                                                 | `SubmissionOutcome` plus updated game view                                                                                                                                                                                    |

The core rejects invalid/expired/wrong-scope tokens when building handles and maps its errors through the adapter. `get_game_state`, `get_game_history`, and `get_game_messages` accept public/seat/spectator/admin handles; `get_game_actions`, `send_game_message`, `pass_game_message_priority`, `get_game_updates`, and `submit_game_action` require a `SeatHandle`. `record_thought` and `get_thoughts` use the separate `ThoughtService`, which accepts only seat tokens and scopes by `(game_id, seat)` from the token claims.

## Deferred / not in core

- `validate_deck` — `create_game` already resolves and validates every deck before starting.
- `run_simulation`, `get_simulation` — batch simulation removed; all games are controller-driven.
- Built-in `policy` seat controller — seats are driven by humans or agents over MCP.
- `get_legal_actions`, `get_game_decision_choices` — folded into `get_game_actions` and `subscribe_updates` / `get_game_updates`.
- `take_action`, `pass_priority` — folded into `submit_game_action`; priority actions use `{ "action_index": n }` and passing priority just picks the pass action's index.
- Private messages/whispers, message editing/deletion/moderation, rate limiting, and attachments — follow-ups on top of the public board.
- Configurable message-round timeout tuning beyond the per-game `message_timeout_ms` — follow-ups; admin round clearing lands with the P9 web admin controls.
- Optional attaching a message to a game-action submission — messaging stays independent for now.
- `end_game` — implemented with the P9 admin web controls; state edits and moderation remain follow-ups.
- Admin token minting/revocation/denylist and key rotation — follow-ups once hosted/multi-user play needs them.
- `resume_game` and action-log replay — planned in P8 (restore from persisted setup + committed action log; no live-state snapshots yet). Async resume jobs and snapshot acceleration remain deferred.
- `get_game_log` — superseded by `game_history` / `get_game_history`.
- `get_diagnostics_log` — observability and diagnostics.
- Streamable HTTP / HTTPS hosted transport and SSE/WebSocket push — deferred until clients need cross-machine play, external agents, adversarial seat isolation, or push-based UI updates; long-poll `get_game_updates` works in the meantime.
