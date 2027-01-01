# Agent Knights

> AI-driven Magic: The Gathering Commander gameplay and video production system.

Agent Knights runs controller-driven Commander games for humans and AI agents over a transport-neutral core, records them as artifacts, and turns recordings into episode scripts, animation timelines, and rendered video.

## Status

- P0 workspace scaffold complete.
- P1 `agent-knights-core` contracts implemented and tested.
- P2 `agent-knights-mtg` catalog, deck/import, decision mapping, and engine bridge implemented.
- P3 `agent-knights-game` service, handles, actions, messaging rounds, update streams, and history wiring implemented.
- P4 `agent-knights-thoughts` seat-scoped thought service and timeline integration implemented.
- P5 `agent-knights-store` in-memory, SQLite, and Postgres persistence implementations implemented.
- P6 simulator facade, MCP stdio adapter (18 TOON-result tools, including public `search_cards`), and `agent-knights-simulator` CLI implemented.
- P7 in-process and stdio MCP end-to-end validation implemented; manual Zed smoke steps documented in the CLI README.
- P8 persisted-game resume implemented: metadata/action-log persistence, deterministic engine replay with progress reporting, background resume jobs (`resume_game` + `get_resume_status`), fresh update-cursor epochs, and batched catalog loading for setup/decks. Round-2 QA follow-ups add `pass_until` auto-passes, stricter priority skipping, single-answer auto-resolution, and non-significant mechanical cost steps. Replay compatibility records per-action `SimulatorRevision`/prompt-policy metadata, emulates legacy `LegacyV1`/`SkipPolicyV1`/`AutoResolveV1` bridge profiles, and recovers pre-fix engine-rejected aborts by trimming the trailing rejected action and post-abort journal notes.
- P9.4 QA follow-ups implemented: compact seat handles (`ak2.` with a 16-byte HMAC tag; legacy `ak1.` handles still verify) accepted anywhere a seat token is (with `seat_handles` in create/resume/handoff responses, `game_id` inference, expiry/HMAC validation, actionable invalid-token errors, and leak checks), eliminated seats never receive pending decisions, stale/eliminated-owned object candidates are filtered, repeated identical optional triggers reuse one answer via `SimulatorRevision::QaFixesV1`, non-active seats skip priority during an active-player multi-trigger batch, `pass_until: next_stack_change` waits for a new stack object or turn end, `pass_until` prompt docs clarify it only skips priority windows, and auto-resolved declare-blockers emits a history note.
- P9.3 remote MCP transport implemented: `agent-knights-mcp` exposes `AgentKnightsMcpServer::streamable_http`, and CLI `web`/`all` modes mount the MCP Streamable HTTP endpoint at `/mcp` beside the web adapter on one shared simulator, so off-box agents can connect to `https://agentknights.btarr.xyz/mcp` with explicit per-call tokens.
- P9 spectator/admin web adapter and frontend implemented: `agent-knights-web` HTTP/JSON + SSE routes (role-filtered state/history/messages/actions/thoughts, browser watch/spectator + admin username/password session cookies, admin game creation/handoff, card catalog lookup, end/clear-message-round/resume controls, simulator `web` mode and combined `all` mode that shares one in-process GameService/Ironsmith state between MCP stdio and the HTTP API), and the React 19 + TypeScript + Vite 8 + Mantine 9 client (live-table list, mobile-first/wide Commander table with thoughts/history/talk/admin sheets, create-game handoff, admin login) embedded from the Vite build via `rust_embed`.
- Production deployment prepared for `btarr.xyz`: `agent_knights` systemd service runs `agent_knights web` from `/opt/agent_knights`, nginx fronts `agentknights.btarr.xyz` (including MCP Streamable HTTP at `/mcp`), CI builds the client and server (`agent_knights.yml`), and the droplet is sized `s-2vcpu-4gb`.
- Async game creation: `GameService::start_create_game`/`create_status`, MCP `create_game` + `get_create_status`, web `POST /api/games` + `GET /api/games/{id}/creation`, and the `/create` page run deck resolution, card loading, validation, and engine startup in a background job with phase/progress reporting. The web game list includes in-progress creations in `creating`, and the home page lists them with a phase label and loading percent.
- P9.6 MCP admin auth: `create_game`/`get_create_status`/`resume_game`/`get_resume_status` require `Authorization: Bearer <AGENT_KNIGHTS_MCP_API_KEY>` over Streamable HTTP (checked in the MCP adapter handlers); other tools keep per-game tokens, `web`/`all` modes require the key configured, and the btarr.xyz deployment supplies it from a prod secret.
- P9.5 hosted store: core store/timeline traits are async, `agent-knights-store` adds `PostgresStore` on a `sqlx::PgPool` (same schema/DTOs as SQLite, `schema_migrations` tracking with an advisory lock, per-game `pg_advisory_xact_lock` sequence assignment), and SQLite offloads `rusqlite` calls to `spawn_blocking`. The simulator accepts `StoreConfig::Postgres` and its constructors are async; the CLI selects `--database-url` (`DATABASE_URL`) or `--store-path`/memory and rejects configuring both. The btarr.xyz deployment creates an `agent_knights` Postgres role/database and sets `DATABASE_URL` in `/opt/agent_knights/.env`.
- Action deadlines and longer table-talk windows: message replies default to 60s per responder; pending game actions carry `expires_at` (`action_timeout_ms`, default 120s; `0` disables) and auto-resolve with a deterministic safe default (priority pass, decline optional trigger, minimal legal choice) through the normal action log; embedded agents prompts explain both deadlines. Table-talk windows pause pending action deadlines, withhold pending actions from seat/update views and reject submissions with `table_talk_in_progress` until the round closes, then re-offer the pending action with its resumed deadline; eliminated seats are skipped in message rotation (but may still post voluntarily), and `subscribe_updates` bootstrap filters pending actions for eliminated seats. Full-game playback: `GET /api/games/{id}/playback` returns the game's timeline track (live-recorded public state frames plus table-talk messages for fresh games, or a deterministic rebuild from the stored action log for persisted/resumed games), and `GET /api/games/{id}/playback/frames/{index}` serves each frame. The game page shows the timeline while live like a DVR: drag back to rewind into recorded frames, pause live to time-shift, and use **Go live** to return to the live table; finished games open directly in the scrubbed view.
- Scripted-client support and engine speed: `--result-format json` for MCP tool results, optional `lazy_priority_seats` on `create_game` for clients that only read their own main-phase and response windows (only on auto-pass revisions, `AutoResolveV1` or newer), a 256 MiB engine thread stack (Ironsmith's `stacker` red zones re-mapped a stack segment on every deep payability check on the default stack), parallel card compilation, the `bench_game` example, and an opt-in Ironsmith patch plus `ironsmith-menu-skip` feature (`patches/README.md`); about 50x faster engine time on the benchmark with the patch.
- Integrated agents: shared `agent-knights-agent-tools` crate (seat/viewer/search tool operations used by both MCP and in-process agents), `agent-knights-agents` harness (per-seat session loop with in-process tools, token-injected model schemas, DeepSeek/OpenAI-compatible chat-completions provider, `HarnessManager`, and a `GameService::set_game_live_hook` lifecycle hook), CLI `AGENT_KNIGHTS_AGENT_*` provider configuration (API key also falls back to `DEEPSEEK_API_KEY`), and per-game per-seat `external`/`integrated` + startup-prompt settings in the create-game page and admin game settings panel (live start/stop/restart reconciliation).
- Knights-Pod (`knights-pod/`): local LLM seat pilots (llama.cpp, or DeepSeek's hosted API) that play four-seat campaigns over MCP stdio, moved here from Zur Lab.
- QA fixes for completed games `e774`/`fbdd`: admin archive export (`GET /api/games/{id}/admin/export`, MCP `export_game`) returns committed actions plus sanitized creation setup (URL deck sources only); history life events carry `amount` and resulting `life`, while damage events carry `amount`; `SimulatorRevision::PacingV1` is current with proven-only priority offers; deck validation derives copy limits from oracle text and handles MDFCs; game setup parsing/catalog loading runs in `spawn_blocking` so creation cannot starve HTTP/SSE; thought journals collapse exact/near-duplicate notes; finished games are classified by terminal status on list/detail endpoints and in the UI; the Thoughts tab loads older thoughts without requiring the Logs tab to be opened and ignores stale responses; and the table keeps eliminated players' board areas stable and freezes turn/timer UI with a winner banner.
- Code quality refactor pass: shared `agent-knights-wire` crate deduplicates web/MCP response DTOs and agent hints; engine split into session/bridge/fake/validation modules with non-hanging shutdown, exhaustive reply validation, revision-profile gating, and typed event labels; closed create/resume job and action-choice states; bounded `UpdateLog` with explicit cursor epochs and cancellable timers; per-scope thought journal locking and transactional timeline batches; peer-aware login rate limiting with configurable CORS/cookie/watch settings; and frontend state/hot-path/accessibility cleanup.
- Deferred follow-up refactor landed: per-seat `SeatSetup` game setup layout, closed `GameTerminal` metadata/actions/updates state (wire JSON shape unchanged), atomic store-level `record_thought` with bounded per-scope journal locks, `Arc`-shared update event payloads and snapshot hand/library slices, infallible handle/viewer state accessors, and early `GameSetup::validate()` on create/resume.
- Producer and renderer crates are still placeholders.

See `docs/history/agent-knights-implementation-plan.md` for milestone progress.

## Workspace layout

```text
public/apps/agent-knights/
├── Cargo.toml
├── docs/history/                 # architecture PRD and implementation plan
├── patches/                      # opt-in Ironsmith patches (see patches/README.md)
├── knights-pod/                  # local LLM seat pilots for Commander campaigns (Python)
├── crates/
│   ├── shared/
│   │   ├── agent-knights-core/   # domain contracts, JWT tokens, timeline/storage traits
│   │   ├── agent-knights-mtg/    # cards, decks, Ironsmith bridge
│   │   ├── agent-knights-artifacts/
│   │   └── agent-knights-store/  # concrete persistence implementations
│   ├── simulator/
│   │   ├── agent-knights-simulator/
│   │   ├── agent-knights-game/
│   │   ├── agent-knights-thoughts/
│   │   └── adapters/
│   │       ├── agent-knights-mcp/
│   │       ├── agent-knights-web/
│   │       └── agent-knights-wire/ # shared web/MCP DTOs, hints, auth/token-leak helpers
│   ├── producer/
│   │   ├── agent-knights-producer/
│   │   └── stages/
│   └── renderer/
│       ├── agent-knights-renderer/
│       └── backends/
└── bins/                         # thin composition roots
```

## Getting started

```bash
cd public/apps/agent-knights
cargo check --workspace
cargo test --workspace
cargo fmt --all --check
```

## Dependency boundaries

- Shared crates (`crates/shared/`) never depend on subsystem crates.
- `agent-knights-game` and `agent-knights-thoughts` stay independent; `agent-knights-simulator` composes them.
- Adapters depend on core and simulator services, never the concrete store.
- Producer and renderer consume artifacts, not simulator runtime state.
- `bins/` are thin composition roots.

## Documentation

- [`docs/history/agent-knights-arch.md`](docs/history/agent-knights-arch.md) — architecture PRD
- [`docs/history/agent-knights-implementation-plan.md`](docs/history/agent-knights-implementation-plan.md) — implementation milestones and checklists
- [`crates/shared/agent-knights-core/README.md`](crates/shared/agent-knights-core/README.md) — core domain contracts
- [`knights-pod/README.md`](knights-pod/README.md) — local LLM seat pilots and campaigns

## Deployment

The hosted deployment lives in [`public/services/btarr.xyz`](../../services/btarr.xyz/README.md): systemd unit `agent_knights.service`, nginx host `agentknights.btarr.xyz`, and the GitHub Actions build/deploy workflow `.github/workflows/agent_knights.yml`. The service runs `agent_knights web` (HTTP/SSE + embedded UI) with `/opt/agent_knights/.env`; games, actions, history, thoughts, and messages persist in the host Postgres database `agent_knights` (`DATABASE_URL`), while cards live under `/opt/agent_knights/data/`.
