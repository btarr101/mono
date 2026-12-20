# agent-knights-web

> HTTP/JSON and SSE browser adapter for Agent Knights.

Exposes simulator services (`GameService`, `ThoughtService`) over HTTP/JSON and serves the spectator/admin frontend assets. Callers are not authenticated by a session: the role is inferred from the token on the request (query `token`, `Authorization: Bearer <token>`, or the `ak_token` cookie), and the JWT claims pick the viewer type. Public requests get public views, seat tokens get seat-filtered views plus pending actions, and spectator/admin tokens get full state. Spectators are strictly read-only; an admin token unlocks admin controls.

## Boundaries

- Depends on `agent-knights-core`, `agent-knights-game`, `agent-knights-thoughts`, `axum`, and `tower-http` (CORS).
- Never depends on the concrete store; tests build the adapter through the simulator facade.
- Shares the core viewer/seat contracts with the MCP adapter, but responses are JSON instead of TOON.

## Running

Build the client first so its Vite output is embedded (see Frontend below), then run the simulator CLI (same cards/store/token flags as the MCP server):

```bash
cd crates/simulator/adapters/agent-knights-web/client && pnpm install && pnpm build
cd -
cargo run -p agent-knights-simulator-cli -- web
```

Binds `--web-addr` / `AGENT_KNIGHTS_WEB_ADDR` (default `127.0.0.1:8787`). Use `--store-path` with `--signing-secret` to include persisted games and enable admin resume.

## Routes

| Method | Path                                                    | Auth        | Description                                                     |
| ------ | ------------------------------------------------------- | ----------- | --------------------------------------------------------------- |
| GET    | `/*` (non-API fallback)                                 | none        | Embedded Vite build with SPA fallback to `index.html`           |
| GET    | `/api/health`                                           | none        | `{"ok": true}`                                                  |
| GET    | `/api/games?offset=&limit=`                             | none        | Paginated live and persisted game metadata                      |
| GET    | `/api/games/{game_id}`                                  | none        | Game metadata (live or persisted)                               |
| GET    | `/api/games/{game_id}/viewer?token=`                    | optional    | Inferred role (`public`, `seat`, `spectator`, `admin`) and seat |
| GET    | `/api/games/{game_id}/state?token=`                     | optional    | Role-filtered `GameStateView` (public, seat, or full)           |
| GET    | `/api/games/{game_id}/history?offset=&limit=&token=`    | optional    | Role-filtered history page                                      |
| GET    | `/api/games/{game_id}/messages?after=&limit=&token=`    | optional    | Message page plus active message round                          |
| GET    | `/api/games/{game_id}/actions?token=`                   | seat token  | Seat `get_game_actions` view (pending/waiting/message/terminal) |
| GET    | `/api/games/{game_id}/events?token=`                    | optional    | SSE stream polling state/messages every 500 ms                  |
| GET    | `/api/games/{game_id}/resume?token=`                    | admin token | Resume status and progress percent                              |
| POST   | `/api/games/{game_id}/resume?token=`                    | admin token | Start/join background resume of a persisted game                |
| POST   | `/api/games/{game_id}/admin/end?token=`                 | admin token | Abort the game (`ended by admin`)                               |
| POST   | `/api/games/{game_id}/admin/clear-message-round?token=` | admin token | Close the active message priority round                         |
| GET    | `/api/thoughts?after=&limit=&token=`                    | seat token  | Seat-scoped thought journal entries                             |

## Auth and errors

- Token lookup order: query `token`, `Authorization: Bearer`, then `ak_token` cookie. Invalid or expired tokens return `401`; tokens for another game or wrong role return `403`.
- Admin routes require an admin JWT scoped to that game. Resume status/start only needs the stateless claim check so a persisted game can be resumed before it is live; state/history/messages/actions/events require a live game (`404` for persisted-but-not-resumed games).
- Core errors map to `404` (not found), `409` (finished, stale action, message/action conflicts, invalid MTG state), `400` (invalid action/setup/pagination, including rules-rejected actions whose pending action stays open), `401`, `403`, and `500` (storage/engine).
- Pagination clamps `limit` into `1..=MAX_PAGE_LIMIT` and defaults to `DEFAULT_PAGE_LIMIT`.
- CORS allows any origin and the `Authorization`/`Content-Type` headers for `GET`/`POST`; clients should keep admin tokens out of URLs and logs (prefer the `Authorization` header for polling).

## Live updates

`GET /events` is an SSE stream that polls the viewer-filtered state, metadata, and messages every 500 ms. It emits an `update` event containing `{metadata, state, messages}` whenever the payload changes and a keepalive comment otherwise. Seat-specific action updates still belong to the MCP seat tools; the web feed is for browser viewing.

## Frontend

`client/` is a React 19 + TypeScript + Vite 8 + Mantine 9 scaffold matching the EDH bracket client stack (Mantine provider/theme, React Router 7 routes, TanStack Query, ky API client). It is currently a layout/routes scaffold pending the design pass (P9.3).

```bash
cd client
pnpm install
pnpm build
```

`pnpm build` writes `client/dist/`, which `src/assets.rs` embeds at compile time with `rust_embed` and serves with SPA fallback. Unknown `/api/*` paths return `404` rather than the SPA shell. `client/dist` is gitignored, so build the client before compiling the Rust crate when you want the embedded UI; without a build, the root route returns a `404` explaining how to build it.

## Testing

```bash
cargo test -p agent-knights-web
```

`tests/p9_web.rs` covers static assets/SPA fallback (when `client/dist` is built), CORS, the role/privacy matrix across state/history/messages/actions/thoughts, pagination, admin control enforcement, SSE streaming, and persisted-game resume progress/tokens.
