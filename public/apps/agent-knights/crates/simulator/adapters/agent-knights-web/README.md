# agent-knights-web

> HTTP/JSON and SSE browser adapter for Agent Knights.

Exposes simulator services (`GameService`, `ThoughtService`) over HTTP/JSON and serves the spectator/admin frontend assets. Callers with no credentials get public views; browser spectators use a server-issued HttpOnly spectator cookie (`POST /api/games/{id}/watch`) for the omniscient watch view; `ak_admin_session` (username/password login) unlocks full state plus admin controls. Explicit tokens (`query token`, `Authorization: Bearer <token>`, or the `ak_token` cookie) still work, and the JWT claims pick the viewer type (`public`, `seat`, `spectator`, `admin`). The browser never receives the core spectator/admin JWTs directly.

## Boundaries

- Depends on `agent-knights-core`, `agent-knights-game`, `agent-knights-thoughts`, `agent-knights-wire`, `axum`, and `tower-http` (CORS).
- Never depends on the concrete store; tests build the adapter through the simulator facade.
- Shares wire DTOs, agent hints, pagination policy, bearer parsing, and token-leak rules with the MCP adapter via `agent-knights-wire`; responses are JSON instead of TOON.
- Admin accounts/sessions live in adapter memory, seeded from env on startup (single admin account; sessions expire after 7 days).

## Running

Build the client first so its Vite output is embedded (see Frontend below), then run the simulator CLI (same cards/store/token flags as the MCP server):

```bash
cd crates/simulator/adapters/agent-knights-web/client && pnpm install && pnpm build
cd -
AGENT_KNIGHTS_ADMIN_USERNAME=admin AGENT_KNIGHTS_ADMIN_PASSWORD_HASH='$argon2id$...' \
  cargo run -p agent-knights-simulator-cli -- web
```

Binds `--web-addr` / `AGENT_KNIGHTS_WEB_ADDR` (default `127.0.0.1:8787`). Use `--store-path` with `--signing-secret` to include persisted games and enable admin resume.

For the combined service (browser + MCP seat agents over the same live `GameService`/Ironsmith state and thought timeline), run the CLI in `all` mode instead of `web`:

```bash
AGENT_KNIGHTS_ADMIN_USERNAME=admin AGENT_KNIGHTS_ADMIN_PASSWORD=secret \
  cargo run -p agent-knights-simulator-cli -- all
```

MCP stdio and the HTTP adapter then share one simulator instance: games created in the browser are immediately visible/playable through MCP seat tools, and web spectators see MCP actions/thoughts/admin changes live.

Admin/creation/handoff/resume JSON responses include `seat_handles` per seat alongside the full `seat_tokens`, matching the MCP adapter's compact `ak1.`/`ak2.` seat credentials. Admin login is configured from env:

- `AGENT_KNIGHTS_ADMIN_USERNAME` — admin username.
- `AGENT_KNIGHTS_ADMIN_PASSWORD_HASH` — Argon2id PHC string (preferred).
- `AGENT_KNIGHTS_ADMIN_PASSWORD` — plain text fallback for local/dev; hashed at startup with a warning.

If neither password form is set (or the username is missing), admin login is disabled (`503` on login) and the UI stays spectator-only. Without login the adapter still allows admin JWT routes for token-based tests/automation.

Web adapter configuration (all optional):

- `AGENT_KNIGHTS_WEB_COOKIE_SECURE` — `true` (default) sets `Secure` on session/watch cookies; set `false` for plain-HTTP local dev.
- `AGENT_KNIGHTS_WEB_COOKIE_SAME_SITE` — `lax` (default), `strict`, or `none`.
- `AGENT_KNIGHTS_WEB_TRUSTED_PROXIES` — comma-separated proxy IPs allowed to supply `X-Forwarded-For`, default `127.0.0.1,::1`; `none` disables proxy trust.
- `AGENT_KNIGHTS_WEB_ALLOWED_ORIGINS` — `*` for any origin, or a comma-separated origin list; default unset means same-origin only (no CORS headers).
- `AGENT_KNIGHTS_WEB_PUBLIC_WATCH` — `true` (default) keeps anonymous `POST /watch` as the documented public-spectator behavior; `false` requires an admin session plus `X-AK-Admin: 1` for watch.

Table-talk voices use a server TTS adapter; without one, narration controls are hidden (browser Web Speech is no longer used). The simulator CLI exposes these as `--tts-*` flags with the env names below:

- `AGENT_KNIGHTS_TTS_ADAPTER` — adapter id: `openai` or `elevenlabs` (unset or `off` disables server TTS).
- `AGENT_KNIGHTS_TTS_API_KEY` — provider API key (sent as OpenAI `Authorization: Bearer` or ElevenLabs `xi-api-key`).
- `AGENT_KNIGHTS_TTS_VOICES` — comma-separated voice ids assigned to seats in order (`slot % voices.length`); required.
- `AGENT_KNIGHTS_TTS_ADMIN_VOICE` — optional voice id for the admin slot.
- `AGENT_KNIGHTS_TTS_MODEL` — provider model, default `gpt-4o-mini-tts` (OpenAI, supports delivery instructions) or `eleven_v4` (ElevenLabs).
- `AGENT_KNIGHTS_TTS_SPEED` — speech speed multiplier, `0.25..=4.0`, default `1.6`.
- `AGENT_KNIGHTS_TTS_INSTRUCTIONS` — delivery prompt passed through to expressive adapters (OpenAI `instructions`); defaults to a theatrical, wildly animated performer direction; `off`/empty clears it. Message text itself is never altered.
- `AGENT_KNIGHTS_TTS_TIMEOUT_MS` — synthesis request timeout, default `30000`.
- `AGENT_KNIGHTS_TTS_CACHE_TTL_MINUTES` — clip cache lifetime, default `10` (10 minutes); `0` keeps clips forever. Cached audio has no provider-side expiry: the bytes are returned by the API and stored locally.

Clips are cached content-addressed by adapter + voice + model + normalized text (600 chars max, cut at a word boundary) + instructions + speed in the `message_audio` table (migration 0005), so identical speech is synthesized (and billed) once per cache TTL window across messages, games, replays and renders; concurrent misses for the same key are coalesced, and expired rows are overwritten on their next cold request. Responses carry an ETag that includes the clip's synthesis time, so a re-synthesized clip is served to clients after the TTL, and `Cache-Control` max-age follows the TTL (`86400` when the cache never expires). Add an adapter by implementing `tts::TtsAdapter` and adding a `TtsAdapterKind` variant. Message pages and SSE payloads carry `tts_enabled` so the client uses server clips when available.

Peer-aware login rate limiting needs the socket peer address. `AgentKnightsWeb::serve` wires `axum` connect info; if the router is mounted directly, serve it via `into_make_service_with_connect_info::<SocketAddr>()`, otherwise all peers share the `unknown-peer` key.

## Production deployment

`btarr.xyz` serves this adapter at `https://agentknights.btarr.xyz` through nginx (`proxy_buffering off`, `proxy_read_timeout 1h` for SSE) to `127.0.0.1:8787`. The `agent_knights` systemd unit runs `/opt/agent_knights/bin/agent_knights web` from `/opt/agent_knights` as user `svc`; `/opt/agent_knights/.env` sets `AGENT_KNIGHTS_SIGNING_SECRET`, `AGENT_KNIGHTS_ADMIN_USERNAME`, `AGENT_KNIGHTS_ADMIN_PASSWORD_HASH`, `DATABASE_URL`, the `AGENT_KNIGHTS_TTS_*` narration settings, cards path, web address, and MCP allowed hosts. CLI `web` mode also mounts the MCP Streamable HTTP endpoint at `https://agentknights.btarr.xyz/mcp`; remote seat agents connect there over HTTPS with per-call tokens. CI builds the client and embeds it via the `agent_knights.yml` workflow; see `public/services/btarr.xyz/README.md` for infra details.

## Routes

| Method | Path                                                         | Auth                                                                       | Description                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ------ | ------------------------------------------------------------ | -------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| GET    | `/*` (non-API fallback)                                      | none                                                                       | Embedded Vite build with SPA fallback to `index.html`                                                                                                                                                                                                                                                                                                                                                                       |
| GET    | `/api/health`                                                | none                                                                       | `{"ok": true}`                                                                                                                                                                                                                                                                                                                                                                                                              |
| POST   | `/api/auth/login`                                            | credentials in body                                                        | Verify username/password, set `ak_admin_session` cookie                                                                                                                                                                                                                                                                                                                                                                     |
| POST   | `/api/auth/logout`                                           | admin session cookie                                                       | Destroy session and clear cookie                                                                                                                                                                                                                                                                                                                                                                                            |
| GET    | `/api/auth/me`                                               | optional session                                                           | `{"admin": bool, "username": string \| null}`                                                                                                                                                                                                                                                                                                                                                                               |
| GET    | `/api/games?offset=&limit=`                                  | none                                                                       | Paginated live and persisted game metadata (`live` is true only for loaded non-terminal games; `seat_lives` for loaded games) plus `creating` on the first page (`offset=0`): in-progress creation jobs with `game_id`, `state`, `phase`, and `progress_percent`                                                                                                                                                            |
| POST   | `/api/games`                                                 | admin session + CSRF                                                       | Start creating a game in the background (optional `table_talk`, default `round_boundary`; `message_timeout_ms`, default 60000; `action_timeout_ms`, default 120000 and `0` disables; optional `tts` setting: `disabled` or `enabled` with optional `speed`/`instructions`); returns `game_id` plus creation progress (`state`, `phase`, `progress_percent`, `message`; tokens/metadata once `ready`)                        |
| GET    | `/api/games/{game_id}/creation`                              | admin session                                                              | Poll creation progress for `game_id`; once `ready`, includes metadata and `seat_tokens`/`seat_handles` (never spectator/admin tokens)                                                                                                                                                                                                                                                                                       |
| GET    | `/api/games/{game_id}`                                       | none                                                                       | Game metadata, `live`, `seat_lives`, and sanitized creation `setup` (URL deck sources only)                                                                                                                                                                                                                                                                                                                                 |
| POST   | `/api/games/{game_id}/watch`                                 | none (or admin session + CSRF when `AGENT_KNIGHTS_WEB_PUBLIC_WATCH=false`) | Issue a game spectator token as an HttpOnly `ak_token` cookie (public by default; gate via config)                                                                                                                                                                                                                                                                                                                          |
| GET    | `/api/games/{game_id}/viewer?token=`                         | optional                                                                   | Inferred role (`public`, `seat`, `spectator`, `admin`) and seat                                                                                                                                                                                                                                                                                                                                                             |
| GET    | `/api/games/{game_id}/state?token=`                          | optional                                                                   | Role-filtered `GameStateView` (public, seat, or full)                                                                                                                                                                                                                                                                                                                                                                       |
| GET    | `/api/games/{game_id}/history?offset=&limit=&token=`         | optional                                                                   | Role-filtered history page                                                                                                                                                                                                                                                                                                                                                                                                  |
| GET    | `/api/games/{game_id}/playback`                              | none                                                                       | Read the game timeline track: live games return incrementally recorded public-state frames (ready immediately, grow with each decision); persisted/resumed games rebuild deterministically from the action log with progress. Includes frame summaries and table-talk messages for the in-page DVR scrubber / Go live controls.                                                                                                                                                             |
| GET    | `/api/games/{game_id}/playback/frames/{index}`               | none                                                                       | Public `GameStateView` snapshot for one playback frame (reconstructed table state at that point in the game)                                                                                                                                                                                                                                                                                                             |
| GET    | `/api/games/{game_id}/messages?after=&latest=&limit=&token=` | optional                                                                   | Message page plus active message round and `tts_enabled` (server TTS configured and the game's TTS setting enabled); `after` pages forward from a cursor, `latest=true` returns the newest page oldest-to-newest, and combining them is rejected with `400`                                                                                                                                                                 |
| GET    | `/api/games/{game_id}/messages/{message_id}/audio?token=`    | optional                                                                   | Cached TTS clip for a stored message (same visibility as the message; pre-warmed by `send_game_message` when TTS is configured, using the game's TTS speed/instructions overrides); `audio/mpeg` with an ETag/304 that changes when re-synthesized, `Cache-Control` max-age following the cache TTL, `404` when the game's TTS setting is disabled, `503` when TTS is not configured                                        |
| GET    | `/api/games/{game_id}/actions?token=`                        | seat token                                                                 | Seat `get_game_actions` view (pending/waiting/message/eliminated/terminal)                                                                                                                                                                                                                                                                                                                                                             |
| GET    | `/api/games/{game_id}/events?token=`                         | optional                                                                   | SSE stream polling state/messages every 500 ms                                                                                                                                                                                                                                                                                                                                                                              |
| GET    | `/api/games/{game_id}/resume?token=`                         | admin token or session                                                     | Resume status and progress percent                                                                                                                                                                                                                                                                                                                                                                                          |
| POST   | `/api/games/{game_id}/resume?token=`                         | admin token or session                                                     | Start/join background resume of a persisted game                                                                                                                                                                                                                                                                                                                                                                            |
| POST   | `/api/games/{game_id}/admin/end?token=`                      | admin token or session                                                     | Abort the game (`ended by admin`)                                                                                                                                                                                                                                                                                                                                                                                           |
| POST   | `/api/games/{game_id}/admin/clear-message-round?token=`      | admin token or session                                                     | Close the active message priority round                                                                                                                                                                                                                                                                                                                                                                                     |
| GET    | `/api/games/{game_id}/admin/settings?token=`                 | admin token or session                                                     | Effective live game settings for a running game: table-talk mode, message/action timeouts, TTS enabled/available flags, resolved TTS speed/instructions (server defaults when unset), and per-seat agent settings (`seat_agents`: `external`/`integrated` + optional startup_prompt) plus `agents_available`                                                                                                                                                                                                                                    |
| POST   | `/api/games/{game_id}/admin/settings?token=`                 | admin token or session + CSRF (session)                                    | Update live game settings while running (`table_talk`, `message_timeout_ms`, `action_timeout_ms`, `tts`: `disabled` or `enabled` with optional `speed`/`instructions`, and `seat_agents`: one `{kind: external|integrated, startup_prompt?}` per seat; omitted fields stay unchanged, empty instructions clear the override); validates TTS speed 0.25..=4.0 and trims/caps startup prompts at 2000 characters, persists into the stored setup, notifies the integrated-agent harness to start/stop/restart seats, and returns the updated effective settings; timeout changes apply to new message rounds and pending decisions |
| GET    | `/api/games/{game_id}/admin/handoff?token=`                  | admin token or session                                                     | Fresh seat tokens for the agent handoff panel (no spectator/admin tokens)                                                                                                                                                                                                                                                                                                                                                   |
| GET    | `/api/games/{game_id}/admin/export?token=`                   | admin token or session                                                     | Archive export: metadata, sanitized setup, and committed action log with tagged payloads                                                                                                                                                                                                                                                                                                                                    |
| GET    | `/api/cards/{name}`                                          | none                                                                       | Card catalog lookup (name, mana cost, type line, oracle text, faces, art)                                                                                                                                                                                                                                                                                                                                                   |
| GET    | `/api/thoughts?after=&limit=&token=`                         | seat token                                                                 | Seat-scoped thought journal entries                                                                                                                                                                                                                                                                                                                                                                                         |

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
- Login failures are rate-limited (`429` after 5 attempts in 5 minutes) per
  socket peer, or per rightmost untrusted `X-Forwarded-For` hop only when the peer
  is a configured trusted proxy. Missing peer context keys `unknown-peer`; direct
  clients cannot spoof keys with `X-Forwarded-For`. Attempts are reserved and
  counted atomically, and passwords are verified against Argon2id in constant time
  with a dummy verify on username mismatch. Expired sessions/failure windows are
  pruned.
- Core errors map to `404` (not found), `409` (finished, stale action,
  message/action conflicts, invalid MTG state), `400` (invalid action/setup/
  pagination, including rules-rejected actions whose pending action stays open),
  `401`, `403`, and `500` (storage/engine) with a structured `{error, code}` body;
  storage/engine 500s return the generic `internal server error` message. Missing
  admin config returns `503` on login.
- Pagination uses the shared policy: defaults to `DEFAULT_PAGE_LIMIT`, rejects
  `limit=0` (`400`), and clamps values above `MAX_PAGE_LIMIT`. Message queries
  use `latest=true` for the newest page; `after` and `latest=true` are mutually
  exclusive.
- CORS is same-origin by default; `AGENT_KNIGHTS_WEB_ALLOWED_ORIGINS` adds explicit origins
  or `*`, and allows the `Authorization`/`Content-Type`/`X-AK-Admin` headers for
  `GET`/`POST`.

## Live updates

`GET /events` is an SSE stream that polls metadata and the newest message page every 500 ms and compares a cheap fingerprint (metadata fields, tail message count/last id, active round, `tts_enabled`); it only builds and serializes the full `{metadata, state, messages}` update when that fingerprint changes, emitting a keepalive comment otherwise. Serialization errors propagate as stream errors instead of emitting empty events. Seat-specific action updates still belong to the MCP seat tools; the web feed is for browser viewing. The client also polls `/history` on a short timer for thoughts/history and falls back to polling when SSE is unavailable.

Object DTOs include per-object `attached_to` (`{kind: "object", object_id}` / `{kind: "player", seat}` / `null`), host `attachments` ids, concise `buffs` strings, and `command_tax` on command-zone commanders. Game list/detail entries also include `live` (loaded and non-terminal) and `seat_lives` for loaded games (`[{seat, life}]` or `null`). History game payloads carry optional `amount` for damage/life events and resulting `life` for life events.

## Frontend

`client/` is the React 19 + TypeScript + Vite 8 + Mantine 9 spectator/admin app matching the EDH bracket client stack and the Agent Knights flat-table design (`docs/history/spectator-admin-ui-design.md`, assets in `docs/history/ui-design/`).

```bash
cd client
pnpm install
pnpm dev      # Vite dev server proxying /api to 127.0.0.1:8787
pnpm build    # tsc -b && vite build -> client/dist
pnpm lint
pnpm test     # Vitest unit tests
```

Implemented screens and flows:

- `/` keyed live-table list with Creating (in-progress game creations with phase label and loading percent, polled automatically), Live / Resumable / Finished sections classified by terminal status first, seat lineups (with current life totals for live games), admin CTA, and admin login modal from the header.
- `/games/:id` mobile-first Commander table: seat strip/chips, collapsible wide seat rail and collapsible desktop Talk/Log story panel, shared table strip (pending decision, stack thumbnail/stack modal with ability wording for stack abilities, combat chip), four-corner/two-seat mats in counterclockwise seat order, card art tiles with Scryfall images and catalog oracle text, attached equipment/aura stacks + Attached/Buffs & state in the card detail sheet, lands row, horizontally scrollable edge-faded carousel boards (arrow controls) and fanned hand row, library/graveyard/exile piles, command zone with command-tax badge, zone sheets, card detail sheet, overlayed thought bubbles (latest per seat, 10s auto-fade/pause, gentle pop sound on reveal, no mat reflow) and narration-tied talk bubbles (shown only while a seat's clip is playing, with thoughts stacked below them, a short post-speech linger/fade, hover pause, and dismiss buttons on both bubble types), per-seat Thoughts modal newest first with independent older-page loading/loading state/stale-response guards), newest-first Talk sheet, server voice narration (TTS clips when `tts_enabled`, no browser Web Speech; single-channel queue with header Voice toggle + configurable voice rate; no manual per-message play controls; history is never spoken on load, and talk bubbles only appear while a clip is actively speaking or lingering), compact reverse-chronological history/log (Plays/All detail toggle, round/turn groups, humanized specific play lines with amounts/life deltas, seat/type filters), active-turn mat outline, read-only pending decision details, SSE live updates with reconnect banner + polling fallback, action timer that follows updated `expires_at` deadlines, board minimum heights with an explicit defeated/empty board slot for eliminated players, frozen turn/timer display and winner/draw banner for terminal games, and admin panel (end game, clear message round, live game settings for table talk, TTS enable/speed/instructions, message/action timeouts, and per-seat external/integrated agents with startup prompts, resume progress, on-demand handoff tokens/prompts, diagnostics).
- `/create` admin game creation (2–4 seats, deck URL/decklist input, table talk
  mode, message/action timeouts, TTS toggle, max turns/seed) with background creation progress phases and a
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

`tests/p9_web.rs` covers static assets/SPA fallback (when `client/dist` is built), default/configurable CORS, the role/privacy matrix across state/history/messages/actions/thoughts, pagination policy, admin control enforcement, SSE update/keepalive diffing, persisted-game resume progress/tokens, watch-session omniscient cookies plus configurable watch gating/cookie flags, admin login/logout/session CSRF header checks, peer/trusted-proxy login rate limiting and 429 behavior, admin game creation/failure/handoff, finished-game export/setup/history/list classification, file-path sanitization, health responsiveness during large setup, and card catalog lookup. Unit tests in `src/auth.rs` and `src/cookies.rs` cover password verification, atomic sessions/rate limiting, and cookie parsing/flags; card-index lookup/search lives in `agent-knights-mtg` (`src/cards.rs`) with its own tests.
