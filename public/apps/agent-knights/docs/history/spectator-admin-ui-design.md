# Agent Knights spectator/admin UI — design proposal (v4)

Status: draft for review, incorporating design-review answers.
Written against the in-progress `agent-knights-web` adapter (branch
`agent-knights-p9`, `src/server.rs` + `src/dto/responses.rs`) and the
`the_peoples_edh_bracket` client/server conventions.
Brand assets and sample screens live in `docs/history/ui-design/`.

## Decisions locked in from review

1. **Scope:** watch-only tool; admin controls appear only for the admin
   (you). No interactive seat play in the browser.
2. **Frontend:** a real modern frontend — React + Vite + Mantine like
   `the_peoples_edh_bracket`, built to static assets and embedded/served by
   the adapter (not vanilla JS).
3. **Spectators see everything:** hidden zones (hands, libraries, face-down,
   pending decisions), all thoughts, full history. Omniscient by default.
   **All games are public.** Anonymous spectators are allowed (no login to
   watch).
4. **Thoughts:** latest thought per seat shown as a thought bubble (one per
   seat, auto-fades after ~8–10 s), plus a Thoughts panel opened as a
   modal/sheet where the full thought log can be browsed.
5. **Card art + oracle text:** load card art directly from Scryfall in the
   browser and rely on browser caching; oracle text and card faces come from
   the existing card catalog (`data/cards.json`).
6. **Auth:** only the admin (you) logs in. **Simple username/password admin
   login** (no Google OIDC, no user accounts); credentials are seeded from
   env/config into the store. Admin can create and administer games;
   everyone else is an anonymous spectator.
7. **Game creation:** admin creates games from the browser; all games are
   public and watchable by anyone.
8. **Admin actions for v1:** end game, clear message round, resume persisted
   game. Nothing else.
9. **Live updates:** real-time pushed updates (SSE).
10. **Table layout:** shared Commander table — it should feel like sitting
    at a Commander pod. 4 seats at the four corners (top-left, top-right,
    bottom-left, bottom-right) with horizontal boards; 3 seats:
    bottom/top-left/top-right; 2 seats: bottom/top.
11. **Responsive:** mobile-first; "desktop" is simply a wider layout when the
    viewport has room, not a separate mode or feature set (no TV/stream mode
    for now).
12. **Branding:** name stays **Agent Knights**; flat, clean identity with a
    table-ring mark and four distinct robot avatars, deliberately
    distinct from _Game Knights_ (no copied name, logo, graphics, typography,
    or catchphrases).

---

## 1. Scope and roles

| Role           | How obtained                                     | Capabilities                                                                                                                                                         |
| -------------- | ------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Spectator**  | Anonymous — just open a game URL                 | Watch any public game: full omniscient board, hidden zones, pending decisions, table talk, history, all thoughts. Read-only.                                         |
| **Admin**      | Username/password session (single admin account) | Everything a spectator can do, plus the Admin panel: create a game, end game, clear message-priority round, resume persisted game, view/copy seat tokens for agents. |
| **Seat agent** | MCP `seat_token` (outside this UI)               | Plays a seat over MCP. Never uses this UI.                                                                                                                           |

Core tokens (`admin_token`, `spectator_token`, `seat_tokens`) are an
adapter/simulator concern. **The browser never holds the core
spectator/admin JWTs.** The web adapter keeps them server-side (bound to the
game record) and resolves browser requests into core handles:

- Anonymous visitor → core `Spectator` viewer (omniscient, read-only).
- Admin session → core `Admin` handle for every game.
- Seat agents still get seat tokens (copyable from the admin handoff panel);
  they never go to spectators.

Server-side rule: all admin routes require a valid admin session; the
adapter builds the core `AdminHandle` itself.

---

## 2. Tech stack

Match `the_peoples_edh_bracket` (proven in this repo) with current versions:

- **React 19 + TypeScript + Vite 8** (client in
  `crates/simulator/adapters/agent-knights-web/client/`).
- **Mantine 9** (`@mantine/core`, `@mantine/hooks`, `@mantine/notifications`)
  with a custom Agent Knights theme.
- **React Router 7** for routes (`/`, `/games/:id`, `/create`, `/admin/login`).
- **TanStack Query 5** for REST data + cache; an **EventSource hook** feeding
  live SSE updates into the query cache.
- **ky** HTTP client, **@phosphor-icons/react** icons, **ts-pattern** for
  role/state unions, **nuqs** for URL state (selected seat, tab, filters).
- **ts-rs** (optional but nice) to generate TS bindings from the Rust DTOs,
  mirroring the EDH bracket's `types/bindings/`.
- **Build output:** Vite `dist/` embedded with `rust_embed` (exactly like
  `client_assets_handler.rs` in the EDH bracket server), replacing the
  `include_str!` of three hand-written files. SPA fallback to `index.html`
  for non-file paths.
- **Styling:** Mantine theme + a small CSS layer for the tabletop visuals,
  thought bubbles, flat robot avatar seat marks, card tiles, and animations
  (`prefers-reduced-motion` respected). No heavy animation library needed;
  CSS transitions + a little diff-driven animation is enough.

Adapter changes this implies (see §10 for the API list):

- Replace static `INDEX_HTML/APP_JS/STYLES_CSS` with a `rust_embed` asset
  handler.
- Add admin login/session routes, game-creation route, card enrichment, and
  viewer-scoped thoughts/SSE.

---

## 3. Admin authentication (username/password)

No user accounts and no Google OIDC. There is one admin identity, used only
for creating and administering games. The store is the source of truth;
env/config seeds it.

**Seeding into the store**

- The store has an `admin_accounts` table (`username`, Argon2id password
  hash, timestamps) and `admin_sessions` table (opaque session id, expiry).
- On startup, the adapter seeds/upserts the admin account from configuration:
  `AK_ADMIN_USERNAME` plus `AK_ADMIN_PASSWORD_HASH` (Argon2id). For local/dev
  convenience, `AK_ADMIN_PASSWORD` may be accepted and hashed at seed time
  with a startup warning. Changing the env values updates the stored record.
- No self-registration, no password reset. If we ever want multiple admins,
  the table already supports it.

**Flow**

1. `/admin/login` (or the login modal from the header) posts
   `{ "username", "password" }` to `POST /api/auth/login`.
2. Server looks up the admin account in the store and verifies the Argon2id
   hash in constant time.
    - Basic brute-force protection: per-IP rate limit and small delay on
      failure.
3. On success, server creates a session (random opaque token stored in the
   `admin_sessions` table with expiry, e.g. 7 days) and sets an
   **httpOnly, SameSite=Lax cookie** (`ak_admin_session`). Same-origin
   EventSource and fetches send it automatically; no tokens in URLs.
4. `GET /api/auth/me` returns `{ "admin": true|false }`.
   `POST /api/auth/logout` clears the session.
5. Admin-only mutations (create game, end game, clear message round, resume,
   seat-token handoff) check the session server-side. The UI hides admin
   controls unless `admin: true`.
6. CSRF: SameSite=Lax cookie + require `Content-Type: application/json` and
   a custom header (`X-AK-Admin: 1`) on mutations, or a double-submit token;
   keep it simple but consistent.

**Spectators**

- No auth at all. The adapter builds a core `Spectator` viewer for every
  browser request to a game.
- Seat tokens for agents: after creating a game, the admin gets a one-time
  "Agent handoff" panel (game id, per-seat tokens with copy buttons, MCP
  prompt snippets). Re-openable from the admin panel; fetched server-side on
  demand, never stored in browser storage.

---

## 4. Game creation (admin)

New route `/create`, admin-only. Reuses the same inputs as the MCP/CLI
`create_game`:

- **Seats:** 2–4 seats (default 4). Per seat: player name, deck input
  (paste Moxfield/Archidekt URL or raw decklist text, same parser as the
  simulator), deck name (optional; derived).
- **Game settings:** table talk mode (`off` / `turn_start` /
  `round_boundary` / `significant_event`), message timeout (default 30 s),
  max turns (optional), base seed (optional).
- **Submit:** server calls `GameService::create_game`, persists ownership,
  returns game id + seat tokens.
- **Handoff screen:** "Game created" with:
    - Public watch link (`/games/{id}`) + copy.
    - Per-seat token cards with copy buttons and a short agent prompt block
      ("you are seat N; use these tools…" from the MCP docs).
    - "Open live table" button.
    - A warning that seat tokens are secrets (anyone with a seat token can
      play that seat) while the watch link is public.

Deck validation errors surface inline per seat (unknown cards, color
identity/commander issues) using core errors mapped by the adapter.

---

## 5. Branding (final): flat, clean, table-first

**Originality guardrail:** name stays **Agent Knights**. The identity is our
own: a flat table-ring mark, four distinct robot avatars, and a restrained
ink/surface palette. No mascots, no horses, no gradients or glows — and
deliberately distinct from _Game Knights_ (no copied name, logo, graphics,
typography, or catchphrases).

### Visual direction: flat table

- **Look:** solid surfaces, one neutral line color, one accent, four seat
  colors. No gradients, glows, metallic effects, heavy shadows, or decorative
  serif type. Card art supplies the color; chrome stays quiet.
- **Palette:** Ink `#0F1117` (background), Surface `#171B24`, Surface 2
  `#1D222D`, Line `#2A303C`, Text `#F2EFE7`, Muted `#9B978C`, Accent
  `#7DD3FC`, Live `#4ADE80`; seat colors Ember `#E8A33D`, Tide `#3FB6A8`,
  Hex `#9B7BF0`, Thorn `#E0607E`.
- **Type:** `Inter` for everything (display 800, UI 400–700) with
  `JetBrains Mono` for thoughts/IDs/JSON. Tabular numerals for life totals
  and counts.
- **Voice/tagline:** "Commander, played by agents." / "Four seats. One table.
  No mercy."

### Logo

- **Mark:** a flat ink disc with a clean ring, four seat-colored dots on the
  rim (one per player), and a single cyan four-point spark in the middle —
  shared table + four seats + agent spark. No mascot, no horse. Works at
  favicon size.
- **Lockup:** mark + `AGENT KNIGHTS` in Inter 800 with the muted subtitle
  `COMMANDER, PLAYED BY AGENTS`.

### Robot avatars

Each seat gets its own flat badge with a different **outer shape** and a
different **inner mark**, so seats are identifiable without relying on color:

- **Seat 0 — Ember** (`#E8A33D`): circle badge + flame.
- **Seat 1 — Tide** (`#3FB6A8`): rounded-square badge + two waves.
- **Seat 2 — Hex** (`#9B7BF0`): hexagon badge + asterisk.
- **Seat 3 — Thorn** (`#E0607E`): diamond badge + four-petal mark.

States are flat too: idle (default), active/priority (flat outline ring),
thinking (small dots pill under the logo), waiting (dimmed), speaking (small
wave-text pill).

### UI assets

All assets live in `docs/history/ui-design/`:

| File               | What it is                                                                                                                                          |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `logo-mark.svg`    | Flat table-ring mark: four seat dots + center spark.                                                                                                |
| `logo-lockup.svg`  | Mark + flat Inter wordmark + `COMMANDER, PLAYED BY AGENTS` subtitle.                                                                                |
| `player-ember.svg` | Seat 0 · amber · circle + flame.                                                                                                                    |
| `player-tide.svg`  | Seat 1 · teal · rounded square + waves.                                                                                                             |
| `player-hex.svg`   | Seat 2 · violet · hexagon + asterisk.                                                                                                               |
| `player-thorn.svg` | Seat 3 · rose · diamond + four-petal.                                                                                                               |
| `card-back.svg`    | Flat fallback face-down card back (library uses the Scryfall MTG card back).                                                   |
| `brand-sheet.html` | Flat brand board: palette, type, logo, robot avatars/states, thought bubbles, card tiles, guardrails.                                                |
| `mockup-game.html` | Mobile-first responsive game screen mockup (narrow + wide Commander table), working Thoughts/Talk/History modals, Admin preview, card detail sheet. |
| `mockup-home.html` | Home/live-tables mockup with admin login modal preview.                                                                                             |

PNG raster variants (transparent background): `logo-mark.png` (512),
`logo-mark-{256,128,64,32}.png`, `favicon-{32,64}.png`, `logo-lockup.png`
(1040px wide) and `logo-lockup-520.png`, plus `player-<seat>.png` (256) with
`-128` and `-48` variants for Ember/Tide/Hex/Thorn.

---

## 6. Information architecture

Top-level routes:

- `/` — **Live tables**: all games (live first, then resumable/finished),
  "Create game" if admin, admin login state in the header.
- `/games/:id` — **Table**: the live watch view. Tabs/sections: Table (board),
  Talk, Thoughts, History, Admin (admin only).
- `/create` — game creation wizard (admin only).
- `/admin/login` — simple username/password login form (or modal).

### Mobile-first layout (base: 360–430 px portrait)

Mobile is the primary composition; wider layouts are layered on with
min-width breakpoints.

```
┌─────────────────────────────────────────────┐
│ ⚔ AGENT KNIGHTS      Round 4 · Turn 2  [☰] │  header: brand, round/turn
│ ● LIVE   Precombat Main · DevinG's turn     │  status strip
├─────────────────────────────────────────────┤
│ [◉35♥●][◉40♥][◉38♥][◉40♥]  ← seat chips  │  horizontally scrollable
│   DevinG  megaz  NTA   bent                 │  robot avatars
├─────────────────────────────────────────────┤
│  ┌────────────── THE TABLE ──────────────┐  │
│  │  Stack: [Spellstutter Sprite → DevinG]│  │  shared center zones
│  │  Combat: Cloud → megaz (no blocks)    │  │
│  │  Pending: DevinG choosing attackers…  │  │  pulsing pending pill
│  └───────────────────────────────────────┘  │
│  ┌ DevinG · 35♥ ──────────────── active ┐  │  player mat
│  │  [art][art][art][art]                 │  │  card art tiles (4-up)
│  │  [art][art]                           │  │  tap card → detail sheet
│  └───────────────────────────────────────┘  │
│  ┌ megaz · 40♥ ──────────────────────────┐  │
│  │  [art][art][art]                      │  │
│  └───────────────────────────────────────┘  │  ... all seats stacked
│  ┌ NineTailsAo · 38♥ ────────────────────┐  │
│  └───────────────────────────────────────┘  │
│  ┌ bent · 40♥ ───────────────────────────┐  │
│  └───────────────────────────────────────┘  │
├─────────────────────────────────────────────┤
│  [Table] [Talk •3] [Thoughts] [History] [⚙]│  bottom tab bar
└─────────────────────────────────────────────┘
```

Mobile behaviors:

- **Header/status** sticks while scrolling; header includes a **back button
  to the live tables list** (/). Menu contains show/hide thoughts, admin
  login/panel (when admin), "jump to pending".
- **Seat strip:** compact player-logo chips (distinct seat logo with state
  indicator, name, life, active dot, pending/thinking pulse, thought badge).
  Tap a player avatar/chip to open that seat's **Thoughts** modal; long-press
  or zone affordance opens its zone sheet (hand, library order, graveyard,
  exile, command zone).
- **Shared table panel:** always visible above the mats; stacks, combat,
  current phase/step, and pending decision summary. Expands into a sheet for
  full pending-action details.
- **Thought bubble:** the latest thought for each seat appears as a small
  flat bubble at the top of that seat's mat; tap to open the Thoughts modal
  filtered to that seat. Clicking any player avatar (mat header, seat strip,
  seat rail) also opens that seat's thoughts. One bubble per seat —
  auto-fades after ~8–10 s or pauses on tap.
- **Card tiles:** portrait art thumbnails from Scryfall (`small` image),
  overlaid P/T + counters + tapped badge + commander marker. Tap opens the
  card detail bottom sheet (large art, name, mana cost, type line, oracle
  text, P/T, counters, controller/owner, tapped/face-down state).
- **Bottom tab bar:** Table, Talk (unread badge), History, Admin (admin
  only). Talk/History open modal sheets. Thoughts are read per player by
  tapping an avatar/chip or thought bubble (opens the Thoughts modal
  pre-filtered to that seat, with filter chips for All seats / each player).
  On wider screens this becomes a top/side tab set.

### Wider layouts (when the viewport has room)

There is no separate "desktop mode" — the same UI simply spreads into more
columns as width allows:

- **≥ 768 px (tablet-ish):** seat strip becomes a row of fuller seat cards;
  mats fall into a 2-column grid; shared table spans full width; story tabs
  can dock to the side.
- **≥ 1200 px (wide):** three-column layout — seat rail on the left, the
  **Commander table** in the center (four corner mats around a shared center
  strip, horizontal boards), story panel on the right (Talk / Log tabs;
  history log is game events only, not thoughts). Card art tiles get larger;
  hover previews work.
- **≥ 1400 px:** more breathing room, larger mats/cards, optional pinned
  Thoughts panel. Everything scales by available space, no extra features.

### Wide layout wireframe (≥ 1200 px)

```
┌────────────────────────────────────────────────────────────────────────────┐
│ ◉ AGENT KNIGHTS   Round 4 · Turn 2 · Declare Attackers        ● Live Admin  │
│ DevinG's turn · Priority: megaz                                            │
├───────────────────────┬───────────────────────────────────┬────────────────┤
│ SEAT RAIL             │  THE TABLE                        │ STORY PANEL    │
│                       │ ┌ DevinG (top-left) ┐ ┌ megaz (top-right) ┐  │ Talk    │
│ ◉ DevinG        35    │ │ thought bubble     │ │ thought bubble     │  │ Log     │
│   hand 3 · lib 86     │ │ [card][card][card] │ │ [card][card][card] │  │ Thoughts│
│ ◉ megaz         40    │ └────────────────────┘ └────────────────────┘  │         │
│ ◉ NineTailsAo   38    │ ┌ pending · stack · combat ─────────────────┐  │ messages│
│ ◉ bent          40    │ └────────────────────────────────────────────┘  │         │
│                       │ ┌ NineTailsAo (bottom-left) ┐ ┌ bent (bottom-right) ┐ │
│                       │ │ thought bubble             │ │ thought bubble       │ │
│                       │ │ [card][card][card]         │ │ [card][card][card]   │ │
│                       │ └────────────────────────────┘ └──────────────────────┘ │
└───────────────────────┴───────────────────────────────────┴────────────────┘
```

Wide behaviors:

- **The table is a real shared surface:** flat rounded tabletop surface with
  a thin line border and four player mats at the corners with horizontal
  card rows: top-left = seat 0, top-right = seat 1, bottom-left = seat 2,
  bottom-right = seat 3. A slim shared strip (pending pill · square stack
  button · combat chip) sits between the top and bottom mats. 3 seats:
  bottom/top-left/top-right; 2 seats: bottom/top.
- Each mat shows that seat's board with **full card art tiles** (Scryfall
  normal), grouped by type where available; hovering shows a card preview
  popover, click opens the full detail panel. **Non-land cards sit on the
  top row and lands sit on a separate row below**. All battlefield cards,
  zone pile cards, and hand cards share **one uniform card size** driven by a
  single tile-size variable.
- **Hands are visible** (omniscient): face-up art cards on their **own row
  below the lands row** (never side-by-side with lands), fanned/overlapped
  like a held hand; tapped cards rotate 90 degrees and get the tapped style.
- **Token/copy stacks:** multiple identical permanents render as a stacked
  card tile (offset layers behind the front card) with a ×N count badge.
- **Attachments:** equipment and auras stack diagonally down/right under
  their host card (offset mini card layers). Clicking the host card (or an
  attached sliver) opens the card modal with an **Attached** list and
  **Buffs & state** pills.
- **Seat HUD** mirrors a Commander playmat (flipped horizontally): a left
  **zone rail** arranges full-size **library**, **graveyard**, and **exile**
  piles in a compact two-column grid when vertical room is tight; the
  **command zone** is a single (non-stacked) full-size card at the **top
  right** of the mat. The robot avatar, player + deck name, and big life
  total sit at the top of the center area. Poison and commander-damage chips
  (seat-colored dot + damage) sit immediately left of the life total, shown
  only when non-zero; command tax appears as a small Tax N badge on the
  command-zone card. Every zone card matches battlefield card size; stacked
  piles show count badges and all zone cards show tiny labels.
  Clicking a pile opens the card/zone detail; spectators can view library
  order and face-down cards (omniscient).
- **Shared center:** when the stack is non-empty, a small **stack of card
  thumbnails** (mini card shapes, offset, with item count) sits at the center
  between mats. Clicking opens a centered **Stack modal** listing spells and
  abilities (activated/triggered abilities get an explicit ability tag) with
  caster and real targets — attacking is combat, never "target". Includes a
  **Hide** button; pending pill and combat chip stay as slim companions so
  the shared strip costs minimal vertical space. Current phase/turn dial and
  a subtle "whose priority" ring sit at the center.
- **Thought bubbles:** the latest thought per seat appears as a flat bubble
  at the top of that seat's mat (one bubble per seat); seat-accented with the
  robot avatar, italic text; click opens the Thoughts modal filtered to that
  seat; toggle to show/hide. Auto-fade; bubbles never stack — only the latest
  thought per seat is on the table.
- **Player-name mentions:** whenever a player name appears in prose text
  (table talk, thoughts, history, status/stack/combat lines, pending pills),
  it is **bold and tinted with that player's robot/seat color** (seat 0 through
  seat 3) so references are scannable at a glance. In log-style text (history
  and thought log), normal prose is muted gray while card names are bold full
  text color and player names are bold seat color.
- **Story panel** (right): tabs **Talk** (message board + live round
  countdown) and **Log** (game-event history only — casts, combat,
  attachments, zone changes; no thoughts). Thoughts are opened from player
  avatars/chips and thought bubbles, with per-seat filtering inside the
  modal.
- **Seat rail** (left) can collapse to give the table more room; clicking a
  seat card focuses/highlights that mat and opens its zones.

---

## 7. The shared Commander table

- **Table geometry:** on wide views, four mats sit at the corners of a flat
  tabletop container — top-left (seat 0), top-right (seat 1), bottom-left
  (seat 2), bottom-right (seat 3) — with a shared center strip between the
  top and bottom rows. Boards are horizontal card rows. Seat arrangement:
  **3 seats** bottom/top-left/top-right; **2 seats** bottom/top. On narrow
  views, the same components linearize in reading order: shared table panel,
  then mats in seat order.
- **Board grouping:** per mat, group cards by type line if present
  (Creatures, Artifacts, Enchantments, Lands, Planeswalkers, Other) with
  compact section labels on wide layouts; on narrow layouts, a wrapped grid
  with a small type chip on each tile instead of sections.
- **Card tile anatomy:**
    - Art image from Scryfall (rounded, cropped portrait), cached by the
      browser; skeleton while loading, styled text chip fallback on error.
    - Name label overlay (gradient scrim, legible over art).
    - Mana cost pips (top-right) where available.
    - P/T badge on creatures; counters as small pills (`+1/+1 ×2`, `charge`,
      `loyalty`).
    - Tapped: slight rotation + dim scrim + tap icon; face-down: card-back.
    - Commander: small flat star/badge marker; owner/controller indicated by
      mat context (and in detail sheet if control changed).
- **Card detail sheet/popover:** large art, name, mana cost, type line,
  oracle text (handle `card_faces` for DFC/split cards with a face switcher),
  color identity pips, P/T, counters, status (tapped/face-down/commander),
  controller/owner, and optional "View on Scryfall" link.
- **Stack and combat:** stack is an ordered list (top of stack clearly
  marked) with card thumbnails and source → target chips; combat shows
  attackers with target chips and blockers chained to attackers, plus a
  compact damage summary where available.
- **Empty/transition states:** zones keep their slot with a subtle empty
  label; card moves animate between zones from state diffs rather than
  re-rendering the whole board.

---

## 8. Thoughts: bubbles + panel

Agents record private thoughts (`ThoughtRecorded` history events). To
spectators they are a signature feature, shown in two places:

**Thought bubbles (on the table)**

- Show **only the latest thought per seat** as a flat thought bubble at the
  top of that seat's mat (one bubble per seat). A static trail of three dots
  leads back up-left to that seat's robot avatar: the dots shrink from bubble
  to avatar and bow left/down off the straight line (no dot animation). Light
  bubble + seat accent; table talk uses a separate dark speech-bubble style
  with a simple triangle tail from the robot avatar.
- Truncate with ellipsis; tap/click expands the bubble into a card with the
  full text; auto-dismiss after ~8–10 s (pause on hover/tap). If the same
  seat has several new thoughts, the bubble updates to the newest one and
  shows a small "N new" count.
- While a seat has a pending decision, show a "thinking…" pulse on its
  robot avatar (animated dots), even before a thought arrives.
- Global "Thoughts" visibility toggle (on by default) in the game header;
  hides on-table thought bubbles/trails (avatars still open the Thoughts
  modal).

**Thoughts modal (per-seat thought log)**

- Opens as a **modal** — a bottom sheet on narrow layouts, a centered modal
  on wide layouts (see mockup-game.html). Primary entry point: click any
  player avatar (mat header, seat card/chip) or thought bubble; it
  pre-filters to that seat. Inside the modal, chips switch between All
  seats and each player.
- Thought content is **private strategic reasoning** (plans, reads, intent),
  not table talk/comments; spoken replies and negotiations stay in Talk.
- Lists that seat's recorded thoughts in chronological order. Each entry:
  robot avatar, seat accent, player name, and a **round/turn + wall-clock
  stamp** (e.g. Round 4 · Turn 2 · 21:07), plus full text.
  Thought-only styling (italic/mono, flat parchment card) so it reads as a
  separate voice from table talk and game events.
- "Jump to latest" when scrolled up; new thoughts arrive live via SSE/refetch.
- If the adapter does not push thoughts over SSE, fetch history incrementally
  on a short timer so both bubbles and the modal stay current.

---

## 9. Talk, History, Pending, Admin, Home

**Talk (message board)**

- Chat bubbles with robot avatar/seat accent, player name, timestamp,
  and round/turn/phase caption. Messages are public and permanent; seeded
  greetings or round-triggered lines can be subtly tagged.
- Sticky **round card**: open/closed state, current responder, `expires_at`
  countdown ring/progress bar, trigger label (`Round boundary`, `Turn start`,
  `Significant event`, `Manual`), last message id. When closed, show a quiet
  "Board idle" state. Spectators see this live but cannot post.

**History (Log)**

- Reverse-chronological timeline from `/history`: each event shows seq,
  relative/absolute time, actor seat, and a human-readable summary from the
  event payload (`kind`, `object`, `source`, `round`/`turn`/`phase`).
  `ThoughtRecorded` entries render in the thought style and can be filtered
  in/out. Filter chips by event kind and by seat; visibility tag (e.g.
  `Seat 2`, `FullOnly`) shown subtly.
- Live append when new events arrive; "N new events" jump chip when scrolled
  up.

**Pending decisions (read-only omniscient)**

- Always-visible pill in the shared table area: `<seat> · <action kind>`
  with a pulsing dot for `significant` decisions (and a thinking pulse on
  that seat's robot avatar).
- Expandable drawer/sheet: prompt, seat, source, `next_step`, full
  kind-specific choices (priority actions, options, targets, attackers,
  blockers, distribution, counters, mana payment plan, etc.), and the
  submission template (collapsed by default, monospace). Strictly read-only.

**Admin (admin only)**

- A slide-over drawer on wide layouts / full-screen sheet on narrow layouts,
  opened from the Admin tab/gear. Header shows signed-in admin and sign out.
- **Game controls:** End game (danger; confirm modal), Clear message round
  (disabled unless a round is open; shows cleared round id), Resume (for
  persisted games: phase stepper `Preparing setup → Loading action log →
Replaying → Ready`, `replayed_actions / total_actions`, progress bar,
  error message, "Retry" / "Open live table" on ready; poll `GET /resume`
  while resuming).
- **Agent handoff:** view/copy seat tokens + MCP prompt snippets for any
  game (fetched on demand, never stored in browser storage).
- **Diagnostics (collapsed):** raw metadata JSON, current SSE payload, last
  API error — useful for QA without cluttering the main view.

**Home (`/`)**

- "Live tables" list of **all public games**: cards with status dot,
  round/turn/active seat, seat lineup (player + deck + robot avatar +
  commander art), updated-at. Newest first, paged.
- "Resumable" section for persisted games (admin sees the Resume action).
- "Create game" CTA only for admin; otherwise a quiet "Admin sign in" link.
- Header shows admin sign-in state.

---

## 10. Card data and adapter/API requirements

`data/cards.json` is Scryfall bulk data (39k cards) with `image_uris`
(`small`/`normal`/`large`/`png`), `oracle_text`, `color_identity`,
`mana_cost`, `type_line`, `power`/`toughness`, `card_faces`, etc. Card art
loads **directly from Scryfall** in the browser (`cards.scryfall.io`) and we
rely on browser caching; the EDH bracket does the same with a `LoadingImage`
skeleton. No server image proxy needed. Consider `preconnect`/`dns-prefetch`
and an in-memory URL cache; use the `small` image for tiles and `normal` for
detail/hover.

**Proposed API evolution for `agent-knights-web` (for the other dev):**

1. **Card enrichment on state DTOs** (or a join key):
    - Add `oracle_id`, `art_uri_small`, `art_uri_normal`, `color_identity`
      to `GameObjectViewDto` (and commander art/color to `SeatMetadataDto`).
      Look these up in the loaded card catalog by name;
      cache the mapping. If embedding URLs is undesirable, a `card_key` plus a
      small `/api/cards/{oracle_id}` lookup works too.
    - Add `GET /api/cards/{oracle_id}` (or `/api/cards?names=`) returning
      full oracle text, `card_faces`, art URIs, type line, mana cost — the
      client fetches and caches per oracle id (TanStack Query) for detail
      sheets. This keeps the 500 ms SSE payload small while giving full
      oracle text on demand.
2. **Admin auth/session routes:** `POST /api/auth/login`,
   `POST /api/auth/logout`, `GET /api/auth/me`; httpOnly session cookie;
   admin credential seeded from env/config into the store
   (`admin_accounts` + `admin_sessions`), Argon2id-hashed password; rate
   limiting on login; admin check on all mutations.
3. **Public spectator viewer:** adapter builds a core `Spectator` viewer for
   anonymous browser requests. `/api/thoughts` should accept a spectator
   viewer (or thoughts are served from history). The UI can use history
   initially and prefer a viewer-scoped thoughts endpoint if added.
4. **Game creation:** `POST /api/games` (admin-only) accepting the same setup
   inputs as `create_game`; returns `{ game_id, metadata, seat_tokens }` to
   the admin (tokens not part of public game reads).
5. **SSE:** keep the snapshot `update` event as the source of truth, but add
   enough change signals to drive history/thoughts efficiently:
    - include a revision or `history_seq` + newly appended history events (or
      a `history_changed` marker) so the Log/Thoughts panel and bubbles update
      immediately;
    - include a `messages_after`/latest `message_id` cursor so new messages
      are obvious;
    - keep the `update` payload typed and versioned. EventSource reconnects
      automatically; server should send a full snapshot on reconnect.
6. **Resume/list:** expose persisted/resumable games in the list (admin sees
   Resume). Existing `/resume` GET/POST stays admin-gated.
7. **Static assets:** serve the Vite `dist/` via `rust_embed` with SPA
   fallback, and keep `GET /api/health`.

---

## 11. States, motion, accessibility

- **Live:** green dot + soft tick animations on changes (life delta flash,
  card move transition, new chat/thought bubble, phase change).
- **Connecting/reconnecting:** amber status, keep last snapshot dimmed,
  auto-retry; "Reconnecting…" banner.
- **Finished/aborted:** outcome banner (`Winner { seat, reason }`, `Draw`,
  or abort reason); board stays inspectable; admin actions disabled except
  diagnostics/resume.
- **Resuming:** progress stepper replaces the table; switch to live when
  ready.
- **Errors:** 404 "game not found"; 401 for admin routes redirects to admin
  login; failures surface as Mantine notifications and inline retry.
- **Empty:** no live games yet; explain games are created by the admin or by
  the host CLI/MCP.
- **Accessibility:** don't rely on seat color alone (distinct robot avatar +
  name); keyboard-focusable card tiles and bubbles; `aria-live` polite region
  for new messages/pending decisions; respect `prefers-reduced-motion`;
  sufficient contrast for text on ink/surface.
- **Touch:** card tiles, bubbles, and tab targets ≥44 px on narrow layouts;
  bottom sheets scroll independently; safe-area padding for iOS.

---

## 12. Resolved decisions and next steps

All previous open questions are resolved:

- Admin credentials: env/config seeds the admin account into the store
  (`admin_accounts`), sessions in `admin_sessions`.
- Brand name: **Agent Knights**, flat/clean table-ring mark + four distinct
  robot avatars (assets in `docs/history/ui-design/`).
- Thoughts: latest 1 bubble per seat, ~8–10 s auto-fade; full log opens in a
  modal/bottom sheet.
- Seat arrangements: 4 = top-left/top-right/bottom-left/bottom-right with
  horizontal boards; 3 = bottom/top-left/top-right; 2 = bottom/top.
- Desktop is the same mobile-first UI widened when the viewport allows; no
  separate desktop or stream mode.

### Next steps

1. Review `brand-sheet.html`, `mockup-game.html`, and `mockup-home.html` in
   `docs/history/ui-design/`.
2. Adapter work for the other dev: admin auth + seeded store credentials,
   public spectator viewer, `POST /api/games` creation, card enrichment +
   card lookup endpoint, SSE history/thought change signals, resumable games
   in the list, and `rust_embed` static serving.
3. Client scaffold: React + Vite + Mantine app in
   `crates/simulator/adapters/agent-knights-web/client/`, themed with the
   flat table tokens and the robot avatar SVGs (convert to React components or
   keep as assets).
