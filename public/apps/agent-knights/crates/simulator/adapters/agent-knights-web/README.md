# agent-knights-web

> HTTP/JSON and SSE browser adapter for Agent Knights.

Exposes simulator services (`GameService`, `ThoughtService`) over HTTP/JSON and serves the spectator/admin frontend assets. Callers with no credentials get public views; browser spectators use a server-issued HttpOnly spectator cookie (`POST /api/games/{id}/watch`) for the omniscient watch view; `ak_admin_session` (username/password login) unlocks full state plus admin controls. Explicit tokens (`query token`, `Authorization: Bearer <token>`, or the `ak_token` cookie) still work, and the JWT claims pick the viewer type (`public`, `seat`, `spectator`, `admin`). The browser never receives the core spectator/admin JWTs directly.

## Boundaries

- Depends on `agent-knights-core`, `agent-knights-game`, `agent-knights-thoughts`, `axum`, and `tower-http` (CORS).
- Never depends on the concrete store; tests build the adapter through the simulator facade.
- Shares the core viewer/seat contracts with the MCP adapter, but responses are JSON instead of TOON.
- Admin accounts/sessions live in adapter memory, seeded from env on startup (single admin account; sessions expire after 7 days).

## Running

Build the client first so its Vite output is embedded (see Frontend below), then run the simulator CLI (same cards/store/token flags as the MCP server):

```bash
cd crates/simulator/adapters/agent-knights-web/client && pnpm install && pnpm build
cd -
AK_ADMIN_USERNAME=admin AK_ADMIN_PASSWORD_HASH='$argon2id$...' \
  cargo run -p agent-knights-simulator-cli -- web
```

Binds `--web-addr` / `AGENT_KNIGHTS_WEB_ADDR` (default `127.0.0.1:8787`). Use `--store-path` with `--signing-secret` to include persisted games and enable admin resume.

For the combined service (browser + MCP seat agents over the same live `GameService`/Ironsmith state and thought timeline), run the CLI in `all` mode instead of `web`:

```bash
AK_ADMIN_USERNAME=admin AK_ADMIN_PASSWORD=secret \
  cargo run -p agent-knights-simulator-cli -- all
```

MCP stdio and the HTTP adapter then share one simulator instance: games created in the browser are immediately visible/playable through MCP seat tools, and web spectators see MCP actions/thoughts/admin changes live.

Admin/creation/handoff/resume JSON responses include `seat_handles` per seat alongside the full `seat_tokens`, matching the MCP adapter's compact `ak1.` seat credentials. Admin login is configured from env:

- `AK_ADMIN_USERNAME` — admin username.
- `AK_ADMIN_PASSWORD_HASH` — Argon2id PHC string (preferred).
- `AK_ADMIN_PASSWORD` — plain text fallback for local/dev; hashed at startup with a warning.

If neither password form is set (or the username is missing), admin login is disabled (`503` on login) and the UI stays spectator-only. Without login the adapter still allows admin JWT routes for token-based tests/automation.

## Production deployment

`btarr.xyz` serves this adapter at `https://agentknights.btarr.xyz` through nginx (`proxy_buffering off`, `proxy_read_timeout 1h` for SSE) to `127.0.0.1:8787`. The `agent_knights` systemd unit runs `/opt/agent_knights/bin/agent_knights web` from `/opt/agent_knights` as user `svc`; `/opt/agent_knights/.env` sets `AGENT_KNIGHTS_SIGNING_SECRET`, `AK_ADMIN_USERNAME`, `AK_ADMIN_PASSWORD_HASH`, the SQLite store path, cards path, web address, and MCP allowed hosts. CLI `web` mode also mounts the MCP Streamable HTTP endpoint at `https://agentknights.btarr.xyz/mcp`; remote seat agents connect there over HTTPS with per-call tokens. CI builds the client and embeds it via the `agent_knights.yml` workflow; see `public/services/btarr.xyz/README.md` for infra details.

## Routes

| Method | Path                                                    | Auth                   | Description                                                                                                                                                                                                                                                            |
| ------ | ------------------------------------------------------- | ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| GET    | `/*` (non-API fallback)                                 | none                   | Embedded Vite build with SPA fallback to `index.html`                                                                                                                                                                                                                  |
| GET    | `/api/health`                                           | none                   | `{"ok": true}`                                                                                                                                                                                                                                                         |
| POST   | `/api/auth/login`                                       | credentials in body    | Verify username/password, set `ak_admin_session` cookie                                                                                                                                                                                                                |
| POST   | `/api/auth/logout`                                      | admin session cookie   | Destroy session and clear cookie                                                                                                                                                                                                                                       |
| GET    | `/api/auth/me`                                          | optional session       | `{"admin": bool, "username": string \| null}`                                                                                                                                                                                                                          |
| GET    | `/api/games?offset=&limit=`                             | none                   | Paginated live and persisted game metadata (`live` is true only for loaded non-terminal games; `seat_lives` for loaded games)                                                                                                                                          |
| POST   | `/api/games`                                            | admin session + CSRF   | Start creating a game in the background (optional `message_timeout_ms`, default 60000; `action_timeout_ms`, default 120000 and `0` disables); returns `game_id` plus creation progress (`state`, `phase`, `progress_percent`, `message`; tokens/metadata once `ready`) |
| GET    | `/api/games/{game_id}/creation`                         | admin session          | Poll creation progress for `game_id`; once `ready`, includes metadata and `seat_tokens`/`seat_handles` (never spectator/admin tokens)                                                                                                                                  |
| GET    | `/api/games/{game_id}`                                  | none                   | Game metadata, `live`, `seat_lives`, and sanitized creation `setup` (URL deck sources only)                                                                                                                                                                            |
| POST   | `/api/games/{game_id}/watch`                            | none                   | Issue a game spectator token as an HttpOnly `ak_token` cookie                                                                                                                                                                                                          |
| GET    | `/api/games/{game_id}/viewer?token=`                    | optional               | Inferred role (`public`, `seat`, `spectator`, `admin`) and seat                                                                                                                                                                                                        |
| GET    | `/api/games/{game_id}/state?token=`                     | optional               | Role-filtered `GameStateView` (public, seat, or full)                                                                                                                                                                                                                  |
| GET    | `/api/games/{game_id}/history?offset=&limit=&token=`    | optional               | Role-filtered history page                                                                                                                                                                                                                                             |
| GET    | `/api/games/{game_id}/messages?after=&limit=&token=`    | optional               | Message page plus active message round                                                                                                                                                                                                                                 |
| GET    | `/api/games/{game_id}/actions?token=`                   | seat token             | Seat `get_game_actions` view (pending/waiting/message/terminal)                                                                                                                                                                                                        |
| GET    | `/api/games/{game_id}/events?token=`                    | optional               | SSE stream polling state/messages every 500 ms                                                                                                                                                                                                                         |
| GET    | `/api/games/{game_id}/resume?token=`                    | admin token or session | Resume status and progress percent                                                                                                                                                                                                                                     |
| POST   | `/api/games/{game_id}/resume?token=`                    | admin token or session | Start/join background resume of a persisted game                                                                                                                                                                                                                       |
| POST   | `/api/games/{game_id}/admin/end?token=`                 | admin token or session | Abort the game (`ended by admin`)                                                                                                                                                                                                                                      |
| POST   | `/api/games/{game_id}/admin/clear-message-round?token=` | admin token or session | Close the active message priority round                                                                                                                                                                                                                                |
| GET    | `/api/games/{game_id}/admin/handoff?token=`             | admin token or session | Fresh seat tokens for the agent handoff panel (no spectator/admin tokens)                                                                                                                                                                                              |
| GET    | `/api/games/{game_id}/admin/export?token=`              | admin token or session | Archive export: metadata, sanitized setup, and committed action log with tagged payloads                                                                                                                                                                               |
| GET    | `/api/cards/{name}`                                     | none                   | Card catalog lookup (name, mana cost, type line, oracle text, faces, art)                                                                                                                                                                                              |
| GET    | `/api/thoughts?after=&limit=&token=`                    | seat token             | Seat-scoped thought journal entries                                                                                                                                                                                                                                    |

## Auth and errors

- Token lookup order: query `token`, `Authorization: Bearer`, then the
  `ak_token` cookie. Invalid or expired tokens return `401`; tokens for another
  game or wrong role return `403`.
- Browser reads resolve the viewer server-side: an admin session
  (`ak_admin_session`) wins over `ak_token` and uses a freshly issued admin
  token; otherwise `ak_token` (from `watch`) gives the spectator full view;
  otherwise the request is public.
- Session-authenticated admin mutations (`POST /api/games`, admin actions,
  resume, handoff) require the `X-AK-Admin: 1` header as CSRF protection.
  Explicit admin JWT requests keep the original token-only behavior.
- Login failures are rate-limited per forwarded client (`429` after 5 failures
  in 5 minutes) with a small delay; passwords are verified against an Argon2id
  hash in constant time.
- Core errors map to `404` (not found), `409` (finished, stale action,
  message/action conflicts, invalid MTG state), `400` (invalid action/setup/
  pagination, including rules-rejected actions whose pending action stays open),
  `401`, `403`, and `500` (storage/engine). Missing admin config returns `503` on
  login.
- Pagination clamps `limit` into `1..=MAX_PAGE_LIMIT` and defaults to
  `DEFAULT_PAGE_LIMIT`.
- CORS allows any origin and the `Authorization`/`Content-Type`/`X-AK-Admin`
  headers for `GET`/`POST`.

## Live updates

`GET /events` is an SSE stream that polls the viewer-filtered state, metadata, and messages every 500 ms. It emits an `update` event containing `{metadata, state, messages}` whenever the payload changes and a keepalive comment otherwise. Seat-specific action updates still belong to the MCP seat tools; the web feed is for browser viewing. The client also polls `/history` on a short timer for thoughts/history and falls back to polling when SSE is unavailable.

Object DTOs include per-object `attached_to` (`{kind: "object", object_id}` / `{kind: "player", seat}` / `null`), host `attachments` ids, concise `buffs` strings, and `command_tax` on command-zone commanders. Game list/detail entries also include `live` (loaded and non-terminal) and `seat_lives` for loaded games (`[{seat, life}]` or `null`). History game payloads carry optional `amount` for damage/life events and resulting `life` for life events.

## Frontend

`client/` is the React 19 + TypeScript + Vite 8 + Mantine 9 spectator/admin app matching the EDH bracket client stack and the Agent Knights flat-table design (`docs/history/spectator-admin-ui-design.md`, assets in `docs/history/ui-design/`).

```bash
cd client
pnpm install
pnpm dev      # Vite dev server proxying /api to 127.0.0.1:8787
pnpm build    # tsc -b && vite build -> client/dist
pnpm lint
```

Implemented screens and flows:

- `/` keyed live-table list with Live / Resumable / Finished sections classified by terminal status first, seat lineups (with current life totals for live games), admin CTA, and admin login modal from the header.
- `/games/:id` mobile-first Commander table: seat strip/chips, wide seat rail, shared table strip (pending decision, stack thumbnail/stack modal with ability wording for stack abilities, combat chip), four-corner/two-seat mats in counterclockwise seat order, card art tiles with Scryfall images and catalog oracle text, attached equipment/aura stacks + Attached/Buffs & state in the card detail sheet, lands row, fanned hand row, library/graveyard/exile piles, command zone with command-tax badge, zone sheets, card detail sheet, overlayed thought/talk bubbles (latest per seat, 10s auto-fade/pause, no mat reflow, per-seat Thoughts modal newest first with independent older-page loading/loading state/stale-response guards), newest-first Talk sheet, reverse-chronological history/log with filters, active-turn mat outline, read-only pending decision details, SSE live updates with reconnect banner + polling fallback, action timer that follows updated `expires_at` deadlines, board minimum heights with an explicit defeated/empty board slot for eliminated players, frozen turn/timer display and winner/draw banner for terminal games, and admin panel (end game, clear message round, resume progress, on-demand handoff tokens/prompts, diagnostics).
- `/create` admin game creation (2–4 seats, deck URL/decklist input, table talk
  mode, timeout/max turns/seed) with background creation progress phases and a
  handoff screen (public watch link, seat token copy buttons, agent prompt
  snippets) once the creation job is ready.
- `/admin/login` username/password admin sign-in.

`pnpm build` writes `client/dist/`, which `src/assets.rs` embeds at compile time with `rust_embed` and serves with SPA fallback. Unknown `/api/*` paths return `404` rather than the SPA shell. `client/dist` is gitignored; build the client before compiling the Rust crate when you want the embedded UI; without a build, the root route returns a `404` explaining how to build it.

Brand SVGs from `docs/history/ui-design/` are copied into
`client/src/assets/brand/`; palette/type/table CSS lives in
`client/src/styles/app.css`.

## Testing

```bash
cargo test -p agent-knights-web
```

`tests/p9_web.rs` covers static assets/SPA fallback (when `client/dist` is built), CORS, the role/privacy matrix across state/history/messages/actions/thoughts, pagination, admin control enforcement, SSE streaming, persisted-game resume progress/tokens, watch-session omniscient cookies, admin login/logout/session CSRF header checks, admin game creation/handoff, finished-game export/setup/history/list classification, file-path sanitization, health responsiveness during large setup, and card catalog lookup. Unit tests in `src/auth.rs` cover password verification, sessions, and rate limiting.
