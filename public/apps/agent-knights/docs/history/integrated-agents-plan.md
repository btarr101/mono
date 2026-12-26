# Integrated agents and card search — draft plan

Status: draft / working plan (2026-12-26)
Scope: `public/apps/agent-knights` (`agent-knights-mtg`, `agent-knights-mcp`, `agent-knights-simulator`/CLI, and later web/harness).

## Goal

1. First, give seat agents an MCP tool to search Scryfall card data through Agent Knights.
2. Then, add an **integrated agent harness** that runs with the Agent Knights server so games can be played by server-managed agents, without an external orchestrator or the Python `knights-pod` process required.

The two pieces are ordered deliberately: integrated agents need reliable oracle text/card lookup (the game state views intentionally carry card names/stats but not oracle text), so the card-search tool is the first shared agent capability.

## Current state (findings)

- **Scryfall data already exists locally.** `agent-knights-simulator sync-cards` downloads Scryfall `oracle_cards` bulk data into `cards.json` via `sync_oracle_cards` (`agent-knights-mtg/src/sync.rs`). Records are raw Scryfall card JSON (oracle text, faces, type line, mana cost/CMC, color identity, legalities, keywords, images, etc.).
- **Web has exact-name lookup, not search.** `agent-knights-web/src/cards.rs` builds an in-memory `CardIndex` from `cards.json` for `/api/cards/{name}`; it is name-normalized lookup only and lives in the web adapter.
- **MCP has 17 game/thought/admin tools and no card tool.** Seat agents get `GameStateView` objects (name, mana cost, type line, power/toughness, counters, etc.) but no oracle text or card search. They cannot currently look up a card's rules text, alternative names/faces, or search for answers/effects.
- **`knights-pod/` is an external Python pilot harness.** It starts the simulator over MCP stdio, uses its own oracle-text index from `cards.json`, runs local llama.cpp/DeepSeek pilots and campaigns. It proves the seat loop and card-data need, but it is a separate process/language and not integrated with the server.
- **MCP and web share services through the CLI composition root.** `agent-knights-simulator` already composes `GameService`, `ThoughtService`, web adapter and MCP server in `web`/`all` modes. There is no LLM/agent runtime in Rust today.
- **`knights-pod/` pilots are not full agents.** They use menus, local heuristics and two-vote prompts rather than tool-calling agents. That is useful for speed, but integrated agents should be able to use the MCP tool surface (including card search) directly.

## Non-goals

- Do not add a built-in policy controller or LLM dependency to `agent-knights-game`/engine.
- Do not change game rules, token scoping, or public/seat privacy models.
- Do not depend on live Scryfall HTTP for gameplay tools in v1 (see decision below).
- Do not require external MCP clients for integrated agents, though external MCP seat agents must remain fully supported.

---

## Phase 1 — `search_cards` MCP tool (first deliverable)

### Decision: local Scryfall oracle snapshot first

Use the already-synced `cards.json` (Scryfall `oracle_cards` bulk) as the v1 data source rather than calling `api.scryfall.com` per request.

Why:

- It is the same oracle snapshot the engine/catalog uses, so agents see consistent cards and rules text.
- No network, rate-limit, or availability dependency during a live game; works on the hosted server and local/offline runs.
- Scryfall's bulk download is already an explicit, refreshable step (`sync-cards`) and has no per-request quota.
- Tests can use the existing `cards_small.json` fixture and remain deterministic.

Tradeoffs / future option:

- Local data does not cover live prices, rulings, or the full Scryfall query syntax. Add a separate explicit live-Scryfall adapter later only if agents need those; keep it out of the core game loop and cache/rate-limit it carefully.

### Shared card index / search service

- Move or extract the card index/search logic into `agent-knights-mtg` (which already owns card data/sync) or a small shared card-search module owned by `agent-knights-mtg`.
- Keep the existing web `CardIndex` behavior (`/api/cards/{name}` exact/normalized lookup) working; optionally back it with the shared index to avoid parsing `cards.json` twice.
- Load lazily on first use (or warm in the background at server start, as web `CardIndex` does) from the simulator's configured cards path.
- Store a compact in-memory entry per card (no need to compile Ironsmith definitions):
  - name, normalized name and front-face/alias names
  - mana cost, mana value (`cmc`), type line
  - oracle text (for multi-face cards, join face text in a deterministic format and keep faces available)
  - colors, color identity, power/toughness, keywords
  - Commander legality (and optionally other format flags) from `legalities`
  - `oracle_id`, layout, face names; omit images/prices unless explicitly requested
- Search: case-insensitive matching over name, oracle text and type line; structured filters for type line, oracle text, color identity, colors, mana value range and format legality. Keep the filter set explicit and typed; do not attempt to parse full Scryfall query syntax in v1.
- Pagination and caps: default `limit = 20`, max `50`, `offset` supported; return `total` and `truncated`/`next_offset` so agents can page without dumping thousands of cards.
- Require at least one query/filter; reject empty queries. Trim/normalize whitespace and names (reuse existing name normalization where possible).

### MCP tool shape

Proposed tool: `search_cards` (the description names Scryfall/local oracle data; the name stays short for tokens).

Request fields:

- `query?: string` — free-text substring search across name + oracle text + type line
- `name?: string` — name contains/token match (or exact normalized name when no other filter)
- `oracle_text?: string`, `type_line?: string`
- `colors?: string[]`, `color_identity?: string[]` — use a documented subset/within semantic
- `mana_value_min?: number`, `mana_value_max?: number`
- `format?: string` — e.g. `commander` (defaults to Commander legality filtering only if requested)
- `limit?: number` (default 20, max 50), `offset?: number` (default 0)

Response fields (TOON by default, JSON with `--result-format json`):

- `total`, `offset`, `limit`, `cards`
- Per card: `name`, `mana_cost`, `mana_value`, `type_line`, `oracle_text`, `color_identity`, `colors`, `power`, `toughness`, `keywords`, `legalities` (relevant flags), `card_faces` when present, `oracle_id`; optionally `set`/`released_at` if useful for disambiguation. No image URIs in the default payload.

Wiring:

- Add `search_cards` to `AgentKnightsMcpServer` (`agent-knights-mcp`), using a shared card-search handle passed from the CLI composition root (or `games.catalog().cards_json_path()` if the service is owned by MTG).
- No token/auth required: card data is public. Do not require `game_id`; agents may call it before/outside a game too.
- Update `prompts/server-instructions.md` and the `seat-agent` prompt: use `search_cards` to look up oracle text/card identity, prefer exact card names, and don't paste huge search results into thoughts/messages.

Tests:

- `agent-knights-mtg` unit tests against `cards_small.json`/inline fixtures: name/alias matching, oracle text, type line, colors/color identity, mana value bounds, multi-face cards, pagination/limit caps, empty/no-match results.
- `p6_mcp.rs` integration test: initialize server, call `search_cards` without auth/token, verify result shape and a known fixture card; verify invalid filters produce typed tool errors.
- Existing web `/api/cards/{name}` tests continue to pass if the index is shared.

Acceptance criteria:

- Any seat agent can call `search_cards` over stdio/HTTP MCP and get oracle text/search results from the configured cards file.
- Tool is read-only, public, paginated, and does not leak game/token data or require network access.

---

## Phase 2 — Integrated agent harness

### Desired behavior

The Agent Knights server can host agents as first-class seat players:

- Every seat has an agent mode: **external** (today's behavior: the server returns a seat token/handle and an external client or human plays it) or **integrated** (the server runs an agent session for that seat).
- The mode is chosen **per seat when a game is created, and can be changed while the game is running** (e.g. a seat started external and later handed to an integrated agent, or vice versa).
- An integrated seat can also be given an optional **custom startup prompt** (length-capped) that shapes that seat's persona/strategy on top of the server's base seat prompt.
- Integrated agents use the same Agent Knights tool semantics as external MCP agents (game actions, thoughts, table talk, card search), with only their own seat capability—never admin/spectator or other seats' hidden information.
- External agents/humans can still take any seat; local/remote MCP remains supported.
- A batch/campaign mode can run repeated games with integrated agents (eventually replacing or wrapping `knights-pod`'s orchestration) while preserving existing game logs/thoughts/messages/artifacts.

### Per-seat agent assignment

Seat mode is per seat, not per game, so a table can mix humans/external agents and integrated agents (e.g. seat 0 integrated, seats 1–3 external).

**Request shape** (shared wire DTO on `CreateGameRequest`, index matching seat order, optional — omitted seats default to `external` for backwards compatibility):

- `seat_agents?: SeatAgentRequest[]`
  - `kind: "external" | "integrated"`
  - `startup_prompt?: string` — only meaningful for `integrated`; rejected or ignored for `external`.
- The same per-seat config is exposed on resume and is part of the persisted game setup metadata, so the server knows which seats it owns after a restart.

**Custom startup prompt:**

- Length-capped by a shared constant (proposed 2,000 characters; exact value to confirm) validated in the wire DTO so web, MCP and admin all enforce the same limit. Reject over-limit with a typed error; trim/normalize whitespace.
- Injected as a clearly delimited "player persona / strategy" section after the server's base seat prompt and protocol/tool instructions. It cannot override the tool allowlist, seat scoping, or timeout/action rules — those come from the server prompt and are not editable per seat.
- Treated as untrusted user content for logging/telemetry purposes (never echoed into public history automatically) and kept out of token/secret paths.
- Provider, model, endpoint, API keys, and budgets stay server configuration, not per-seat prompt input.

**Changing mode during a game (admin):**

- Admin endpoint (admin auth only) to set a seat's mode and/or update its startup prompt while the game is live.
  - `external → integrated`: start an `AgentSession` for that seat. The server mints/holds the seat capability internally; decide whether the web client keeps seeing the seat token for takeover/spectating (proposed: keep the token visible to the admin UI so a human can take back over, but the session is the active driver and duplicate submission rules still apply).
  - `integrated → external`: stop/cancel the session and return control to the external client; the seat token already handed out at creation remains valid.
  - Updating `startup_prompt` (or restarting the provider) restarts that seat's session with the new prompt; it does not abort the game.
- Updates are reflected in game setup/history metadata and the admin UI; the admin UI shows per-seat mode toggle, prompt editor with remaining character count, and live agent status.
- MCP agent `create_game` gets the same `seat_agents` fields; admin change-mid-game stays on the HTTP admin API (not exposed as a seat tool).

### Proposed architecture

1. **Shared agent tool service (parity with MCP)**
   - Extract the transport-independent tool operations currently in `AgentKnightsMcpServer` into a reusable tool/service layer (or a small `agent-knights-agent-tools` module/crate) with typed request/response handling.
   - MCP's rmcp handlers become thin wrappers over this service. The integrated harness calls the same service in-process, avoiding loopback JSON-RPC duplication while guaranteeing identical tools, validation, hints, token leak checks, and `search_cards` behavior.
   - Keep MCP as the canonical public contract; add tests that the integrated tool layer matches MCP behavior where practical.

2. **Agent harness service / crate**
   - New layer (e.g. `crates/simulator/agent-knights-agents` or a module owned by the simulator facade) that depends on core/game/thoughts/card-search tool services, not on the web adapter or concrete store.
   - Per-seat `AgentSession`:
     - owns the seat handle/token internally (never returned to clients or written to logs/prompts)
     - tracks update cursor, game status, model context/memory, and cancellation
     - runs the seat loop: state/update long-poll → build model context → call model → execute allowlisted tools (`get_game_state`, `get_game_actions`, `get_game_updates`, `submit_game_action`, `record_thought`, `send_game_message`, `search_cards`, etc.) → repeat until terminal
     - enforces per-turn tool-call budgets, request timeouts, retry/backoff, and action/message deadline awareness
   - A `HarnessManager` owns sessions by `(game_id, seat)`, starts/stops them, prevents duplicate runners for a seat, and surfaces status/errors.

3. **Model/policy abstraction**
   - Trait for an agent policy/provider so the harness does not hardcode one LLM:
     - **Tool-calling LLM agent** (initial integrated agent): OpenAI-compatible HTTP chat completions with tool definitions (works with llama.cpp server, DeepSeek/OpenAI-style endpoints) using `reqwest` and the existing prompt/tool docs. Keep model credentials in server env/config, never seat tokens.
     - **Scripted/heuristic policy** for deterministic tests and no-LLM campaigns (a Rust replacement for some `knights-pod` logic, or a simple test policy that exercises each tool).
     - Optional later: port `knights-pod`'s structured menu-vote strategy as a fast policy separate from the LLM tool-calling loop.
   - Reuse/replace `knights-pod` concepts where useful (prompt caching, model concurrency, action timeout handling), but keep the policy choice pluggable.

4. **Server composition and lifecycle**
   - Extend CLI `agent-knights-simulator` with agent configuration (env/flags): provider/base URL/model/API key, max concurrent sessions, default agent seat indices/profiles, and a new mode or flag for integrated campaigns.
   - `Simulator`/composition root can expose a harness manager alongside games/thoughts and pass the shared tools service.
   - On game creation/resume, start sessions for seats configured as `integrated` once ready; on terminal status/shutdown, cancel and clean up. Seats configured `external` behave exactly as today.
   - Seat mode/startup prompt is stored in game setup metadata (persisted with the game) so resume/restart can restore integrated sessions; server config can still provide a default mode for campaigns/local runs.
   - Admin API/UI (phase 3 of this section):
     - list agent sessions/status for a game
     - set a seat's mode (`external`/`integrated`) and startup prompt at creation or while the game is running (admin auth); start/stop/restart an integrated agent for a seat
     - optionally request "fill seats with integrated agents" on game creation, or a CLI default for local/campaign runs
   - Preserve handoff: manually created games still return seat tokens/handles as today, and external seats remain fully playable by external clients/humans.

5. **Observability and safety**
   - Status per agent: `starting | idle/waiting | thinking | acting | stopped | error` with last error/latency; show in admin sheet.
   - Integrated agents only get an allowlisted tool set scoped to their seat + public card search; model prompts/results are not written to public history. Thoughts/table talk go through the normal journal/message paths.
   - Guard against runaway loops and cost: max tool calls per decision, request timeout, context compaction/summary, optional model token limits, cancellation.
   - Do not let an agent's model failure abort a game silently; surface errors and use normal timeout/default behavior as configured.

### Proposed implementation milestones

- **M0 (this branch):** Plan only; no runtime changes.
- **M1:** Shared card search + `search_cards` MCP tool + prompt/test updates (Phase 1 above).
- **M2:** Extract shared agent tool service from MCP; add a scripted in-process `AgentSession`/`HarnessManager` that drives a full game using fake engine/scripted policy. Add lifecycle tests (start, updates, submit, terminate, cancel, resume hook).
- **M3:** Add tool-calling LLM provider and integrated agent configuration to the CLI/server; per-seat `external`/`integrated` mode + custom startup prompt (length-capped) on create/resume, switchable mid-game via the admin API; admin UI panel for per-seat mode/prompt/status; verify a full local game with mixed and all-integrated seats with `search_cards` available.
- **M4:** Batch campaign mode (N games/workers, model concurrency, result/report artifacts) and durable agent assignment/resume behavior; decide whether to replace or keep `knights-pod` as an external benchmark harness.

### Open questions to settle before M2/M3

1. **Agent model/provider first:** is the target local llama.cpp/OpenAI-compatible server, DeepSeek/hosted API, or both? (Same OpenAI-compatible client can cover most; ask which to prioritize.)
2. **Agent policy style:** start with a full tool-calling agent loop, or port the existing `knights-pod` menu-vote pilot as a fast built-in agent first? (Recommend tool-calling loop first because it exercises `search_cards` and matches MCP agents; keep the pilot as an optional policy.)
3. **Assignment UX (partially settled):** per-seat `external`/`integrated` chosen at game creation and changeable while running, with optional custom startup prompt. Open details: what should the startup prompt character cap be (proposed 2,000), and should the web create-game page default every seat to `external` with an explicit toggle/"fill all integrated" action?
4. **Persistence:** now that seat mode is part of game setup, confirm it should be persisted and auto-restored on resume/restart (recommended), and whether mid-game changes are recorded in game setup history for auditing.
5. **Mid-game switches:** when an admin flips a seat or edits its startup prompt while running, is restarting that seat's session acceptable (simplest), or should the new prompt apply only to the next decision? When switching `external → integrated` mid-game, should the admin UI keep the seat token visible for human takeover (proposed) or hide it?
6. **Card search live data:** confirm local `cards.json` snapshot is sufficient for v1 (recommended); do agents need live Scryfall API syntax/prices/rulings?

## Validation / acceptance for the overall feature

- A game can be created with per-seat `external`/`integrated` modes (including mixed tables), and an integrated seat honors its optional length-capped startup prompt; seat mode/prompt can be changed mid-game by an admin.
- A game created with integrated agents plays to completion with no external agent processes or Python scripts.
- Agents can query `search_cards` (oracle text, card search) and use the result in decisions/thoughts/table talk.
- External seat agents over MCP continue to work identically, including using `search_cards`.
- Tests cover card search deterministically, scripted harness full-game flow, LLM provider request/response handling (mock HTTP), and admin/UI start-stop behavior without requiring a GPU/network in CI.
