# agent-knights-web client

React 19 + TypeScript + Vite 8 + Mantine 9 frontend for the Agent Knights spectator/admin UI. Follows the flat table-first design in `docs/history/spectator-admin-ui-design.md` and the brand assets/mockups under `docs/history/ui-design/`.

## Features

- **Home (`/`)** — public live-table list grouped into Live, Resumable (admin resume), and Finished by terminal status first, with seat lineups/robot avatars and current life totals when the list payload carries them.
- **Game (`/games/:gameId`)** — mobile-first Commander table with a wide three-column layout at `≥1200px` (seat rail + table + story panel) and a 2-column mat grid from `≥768px`. Includes shared strip (pending decision, stack thumbnails + Stack modal showing ability wording for abilities, combat chip), four-corner/two/three-seat mats in counterclockwise seat order, Scryfall card art tiles (with Scryfall token-art fallback) and catalog oracle text/mana symbols, attached equipment/aura offset stacks, card sheet with multi-face switcher (per-face art/text) + Attached/Buffs & state, lands row, fanned hands, zone piles/sheets with empty-slot placeholders (empty piles, command zone, hand, zone/stack sheets), command zone with Tax badge, latest-per-seat overlayed thought/talk bubbles (10s auto-fade/pause, no mat reflow, newest-first per-seat Thoughts modal that loads older thoughts on scroll/automatically without opening Logs and ignores stale responses), newest-first Talk sheet, reverse-chronological History/Log with filters, active-turn mat/player outline and turn-elapsed timer, pending-action countdown bar in the deciding pill and decision sheet (from `expires_at`, rescaled when the server refreshes the deadline during/after table talk), defeated-seat badges and dimmed boards/seat cards with stable minimum-height board slots so eliminated boards do not collapse, winner/draw banner and frozen turn/timer display on terminal games, pending-decision details, SSE live updates with reconnect banner/polling fallback, and an admin panel (end game, clear message round, resume progress, on-demand seat-token handoff/prompts, diagnostics).
- **Create game (`/create`)** — admin-only 2–4 seat setup form with deck URL/raw decklist inputs, background creation progress (deck resolution, card loading, validation, engine start) and a handoff screen with watch link, seat tokens, and Streamable HTTP MCP agent prompt snippets once ready.
- **Admin login (`/admin/login`)** — username/password session sign-in (also available as a header modal).

Anonymous spectators get an HttpOnly spectator cookie from `POST /api/games/{id}/watch`; the client never holds core spectator/admin JWTs. All reads use same-origin cookies. Mutations send `X-AK-Admin: 1` for session-authenticated admin CSRF checks.

## Layout

```
src/
├── api/              # ky client + typed DTOs and request helpers
├── assets/brand/     # logo, robot avatars, fallback card back (from docs/history/ui-design)
├── components/       # sheets/modals, card/zone/history/thoughts/talk/admin UI, login form
├── game/             # table-specific pieces: GameTable, SeatMat, SeatStrip/Rail, StoryPanel, BottomBar, format helpers
├── hooks/            # auth, card lookup, SSE live feed, incremental history, thought bubbles
├── pages/            # HomePage, GamePage, CreateGamePage, AdminLoginPage, ErrorPage
├── styles/app.css    # flat ink/surface tokens, tabletop/bubble/card/sheet styles, responsive breakpoints
├── App.tsx           # providers, router
├── Layout.tsx        # header/login modal for non-game routes
├── theme.ts          # Mantine theme (accent + dark palette)
└── main.tsx
```

## Development

```bash
pnpm install
pnpm dev
```

Vite proxies `/api` and `/mcp` to the simulator web adapter at `http://127.0.0.1:8787` by default. Point it at the hosted server with `VITE_API_PROXY_TARGET=https://agentknights.btarr.xyz pnpm dev`. Run the backend with admin credentials so sign-in/create work:

```bash
AK_ADMIN_USERNAME=admin AK_ADMIN_PASSWORD=secret \
  cargo run -p agent-knights-simulator-cli -- web
```

(`AK_ADMIN_PASSWORD_HASH` is preferred over the plain-text dev fallback.)

## Build

```bash
pnpm build
```

`pnpm build` runs `tsc -b && vite build` and writes `dist/`, which the Rust crate embeds at compile time with `rust_embed` and serves with SPA fallback. Rebuild the Rust binary after rebuilding the client:

```bash
cargo build -p agent-knights-simulator-cli
```

Lint with `pnpm lint`. Design tokens and tabletop styles live in `src/styles/app.css`; brand assets are copied from `docs/history/ui-design/`.
