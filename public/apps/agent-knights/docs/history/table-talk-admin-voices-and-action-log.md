# Agent Knights: admin table talk, table-talk voices, compact action log

Working design notes from a 2026-12-24 request. Three independent workstreams; this note
proposes the split into PRs before implementation.

## Current state

- `GameMessage` (`crates/shared/agent-knights-core/src/messaging.rs`) is seat-only: `seat: SeatId` +
  `player_name`. `Game::send_message(seat, text)` checks for terminal games, seat
  membership, and message-round priority/expiry, then advances or closes the
  `ActiveMessageRound`, pauses the pending-action deadline, appends
  `UpdateEvent::MessagePosted` for everyone, and persists through `MessageStore`.
- Message rounds (`crates/simulator/agent-knights-game/src/game/message_round.rs`) rotate seat
  responders with auto-pass/expiry. `AdminHandle` can currently only end a game or clear
  the round.
- Web has `GET /api/games/{id}/messages` only; the Talk tab is read-only. MCP
  `send_game_message` is seat-only. `GET /api/games/{id}/updates` already delivers
  `MessagePosted` events to seat streams; `message_priority_next_step` includes the
  latest message for open rounds.
- `messages` storage (`crates/shared/agent-knights-store/migrations/0001_init.sql`) has
  `seat INTEGER NOT NULL` (+ `round` added in migration 2). SQLite stores `messages` in
  `sqlite.rs`; Postgres mirrors it in `postgres.rs`.
- History events are extracted raw in `crates/shared/agent-knights-mtg/src/event.rs`: summaries are
  `<Kind>: <object> (<source>)` with duplicated names (`StackObjectAdded: X (X)`) and
  no from/to-zone or target detail. Real game histories are dominated by engine noise:
  step markers (`BeginningOfUpkeep`, `BeginningOfCombat`, ...), mana/tap events, and
  `ZoneChange`/`StackObjectAdded` rows. The Log tab renders every row through
  `HistoryList`: persistent seat/type selects, a `Divider` per row, `py="sm"`, clock,
  actor, summary, phase suffix. `kindLabel` only camel-case splits the raw kind.
- No audio/TTS code exists in the workspace. The producer/renderer crates are still
  placeholders that expect timeline/audio artifacts.

## A) Admin table talk outside rounds

Goal: a signed-in admin can post public table talk at any time during a running game,
independent of seat priority rounds, and have agents/spectators see it as "Admin".

### Design

- **Identity**: replace the bare `seat` on `GameMessage` with a closed
  `MessageAuthor` (`Seat(SeatId)` / `Admin`), keeping `player_name` for display
  (seat name, or `"Admin"`). DTO: `{ author: { kind: "seat", seat } | { kind: "admin" },
  player_name, ... }`; client `GameMessage`/guards/`MessageList` learn the admin author
  (distinct avatar/tone; no seat tone class). No sentinel seat index.
- **Persistence**: migration 5 adds `author_kind TEXT NOT NULL DEFAULT 'seat'` and makes
  `seat` nullable for admin rows (SQLite table rebuild; Postgres `DROP NOT NULL`).
  Existing rows backfill as seat messages. Update memory/SQLite/Postgres stores and DTO
  round-trip.
- **Domain**: add `Game::send_admin_message(text)` sharing message construction with
  seat posts. Admin path:
  - reject terminal games (same as seats);
  - skip seat membership and `NotYourMessagePriority` / expired-round checks;
  - do **not** touch `ActiveMessageRound` (no advance, close, pass reset, or timer
    reset) and do **not** pause/resume pending-action deadlines;
  - still append `UpdateEvent::MessagePosted`, update `metadata.updated_at`, and persist
    through `MessageStore` (persistence failures still fail the game);
  - validate text (non-empty after trim, length cap) and run the same token-leak check
    the seat/MCP path does; admin messages are public.
- **Handles / API**: `AdminHandle::send_table_talk(text)`; web
  `POST /api/games/{id}/admin/table-talk` (admin session + `X-AK-Admin: 1`, or admin
  token) with `{ "text": ... }`, returning `GameMessageDto`. Consistent with the other
  admin routes; no MCP admin tool required for v1 (can add later).
- **Agent visibility**: `MessagePosted` already reaches seat update streams, so agents
  long-polling `get_game_updates` receive admin posts without opening a round. That
  update alone is not enough for prompt context, because the current plumbing cannot
  carry table talk without an open round:
  - `GameActionsViewDto::Pending` (`crates/simulator/adapters/agent-knights-wire/src/responses.rs`)
    carries only `action`; `PendingGameActionDto` and `pending_action_hints`
    (`.../agent-knights-wire/src/agent.rs`) take no messages.
  - MCP `recent_message_context(&game, round)` derives from `round.last_message_id`
    and returns empty when `last_id == 0` — exactly the no-round admin-talk case.
  Fix: make recent-message context round-independent (latest N messages overall,
  including admin lines, independent of `round`), supply it on `Pending` as well as
  `MessagePending` (`GameActionsViewDto` / `PendingGameActionDto` +
  `pending_action_hints`), and include it in MCP `get_game_updates`/`get_game_actions`
  responses. Admin posts show as `player_name: "Admin"` in
  `message_priority_next_step`. Admin posts do not force a response or take a seat
  turn. Test: admin posts while seat X has a pending action and no round open → seat
  X's `get_game_actions`/update context includes the admin line.
- **Reply path**: an agent answering outside a round still calls `send_game_message`;
  with no round open that opens a `Manual` round as today (then round rules apply).
  State this in the design and cover it with a test.
- **UI**: Talk tab gets a compact composer when `isAdmin` and the game is running
  (textarea + send, pending/error state, invalidate/optimistic via SSE refresh).
  Admin messages render in `MessageList` with an Admin avatar/tone; `RoundCard`
  rotation is unchanged. `useGameLive` already picks up message/fingerprint changes.
- **Other touchpoints**:
  - `seed_greetings` (`crates/simulator/agent-knights-game/src/game/mod.rs`) builds `GameMessage`
    directly; route it through the new shared constructor too.
  - Migration `0005` (SQLite + Postgres) adds the author column with CHECK constraints
    encoding the invariant: `author_kind IN ('seat','admin')` and
    `(author_kind='seat' AND seat IS NOT NULL) OR (author_kind='admin' AND seat IS NULL)`.
  - Cover resume/restore, not just live writes: admin message round-trips through
    memory/SQLite/Postgres and resume (`p8_resume` fake `MessageStore`s).
- **Tests**: core game test (admin post allowed with no round and while another seat
  holds the floor; round/timers unchanged; terminal rejected; reply via
  `send_game_message` opens a Manual round); store round-trip plus migration check;
  web route auth/CSRF/token-leak/terminal cases; message page DTO shape. README
  updates in game/web/client.

Open: should admin posts optionally address a specific seat? Recommend no for v1
(independent channel; agents see it via updates/context).

## B) Table-talk voices (dictation)

Interpretation: text-to-speech narration of table talk with a distinct, consistent
voice for each agent/seat. Note that "dictation" usually means speech-to-text input
while "giving each agent voices" is TTS; this plan covers TTS, and speech-to-text
input can reuse the same audio stack later. Confirm with the human whether voice input
is in scope or explicitly deferred. "Screen reader" quality is explicitly not the
target.

### Requirements

- distinct, stable voice per seat/agent (plus an admin voice, or admin opt-out);
- per-message play + optional auto-play of new messages, mute/volume/rate controls;
- no audio autoplay before a user gesture; graceful fallback when unsupported;
- no tokens in audio/text; cached clips for replays and rendered episodes.

### Options

1. **Browser Web Speech API (`speechSynthesis`)** — zero backend, free, offline-ish;
   map each seat to an available `voiceURI` plus pitch/rate. Define a deterministic
   fallback when the OS/browser has fewer/different voices (stable seat→voice hash
   into the available list) and an explicit no-voice/no-support path that hides or
   disables playback controls. Caveats: voice sets vary by OS/browser, quality is
   exactly "screen reader-ish" on many setups, no SSML, and clips cannot feed the
   renderer. Good as an immediate UX MVP/fallback.
2. **Server-side local TTS (Kokoro ONNX / Piper)** — consistent voices across clients,
   no per-request cost, clips cacheable and reusable by producer/renderer. Cost: model
   weight + CPU on the 2 vCPU/4 GB droplet; needs an audio endpoint and artifact
   storage.
3. **Hosted TTS (ElevenLabs/OpenAI/etc.)** — best voices/voice design, per-character
   cost, API key, latency/privacy; put behind the same provider trait with caching.

### Architecture

- **Voice profiles**: deterministic default mapping seat index → voice profile
  (provider, voice id, rate/pitch), optionally overridable per seat in game setup or
  server config; admin gets a distinct profile. Keep profiles as data so the renderer
  can reuse them.
- **Audio delivery**: provider trait; synthesize on demand and cache by provider +
  voice profile (voice id, model, rate/pitch) + normalized text hash in the
  store/artifact layer. Web endpoint
  `GET /api/games/{id}/messages/{message_id}/audio` (or a synthesize POST) with the
  same message read visibility as the text (no widening); bounded text; never echo
  tokens. Hosted providers introduce third-party data sharing/privacy and per-character
  cost, so they stay optional behind the trait.
- **Client**: audio queue hook keyed to new messages; enable/auto-play toggle unlocks
  audio on first click; per-bubble play/pause; skip old history on load; cancel on
  route change; fallback to browser voices if server TTS is unavailable.

### Proposed PRs

1. **B1 — Browser TTS MVP**: seat→voice profile mapping, play buttons, autoplay/mute
   controls, new-message queue (client-only, no backend).
2. **B2 — Server TTS provider**: config-gated provider (Kokoro/Piper local first or
   hosted optional), cached audio endpoint, game voice profiles, integration with B1
   controls; decide provider/quality vs droplet budget.
3. **B3 — Renderer artifacts** (later): reuse the same voice profiles/audio clips in
   produced episode audio.

Open decision: whether browser voices are acceptable for B1, or whether quality
requirements mean going straight to a server TTS provider.

## C) Compact, specific action log

The right-side Story panel Log tab (shared with the mobile History sheet) renders
every engine event. It is verbose and often unspecific.

### Observations

- Sample histories are dominated by step markers, mana add/spend, tap/untap, and
  duplicated-name summaries; actual plays are a small minority.
- Summaries are raw: `ZoneChange: X` (no from/to), `StackObjectAdded: X (X)` (duplicate
  name, no targets/cast distinction), `KeywordAction: X`, bare `LifeLoss` with amount
  separate; `BeginningOfCombat` etc. are rendered as full rows.
- `HistoryList` spends vertical space on filter selects, a `Divider` per row, `py="sm"`,
  and a phase suffix on every row.

### Design

- **C1 — Compact + humanized log**:
  - classification lives at the engine/wire boundary: a closed `HistoryEventCategory`
    in core, exhaustive `EventKind -> category` mapping in `agent-knights-mtg`'s
    event extraction, persisted on the history DTO (legacy rows fall back via
    `from_legacy_kind`), and exposed on `HistoryPayloadDto::Game`. The default Plays
    filter and category dispatch use the closed union; raw `kind` + fields stay for
    archives/replay and kind-specific verbs.
  - dense single-line rows (small type, 2–4px vertical padding, subtle separators only
    between groups/turns instead of per-row dividers); timestamps only at group/turn
    headers or hover;
  - collapse/skip engine-noise kinds in a default **Plays** filter (spells cast/resolved,
    land played, attacks/blocks, damage/life changes, counters, destroy/sacrifice,
    targeting, meaningful zone changes) with an explicit **All events** switch and the
    existing seat/type filters collapsed into a compact toolbar/popover;
  - map kinds through a closed dispatch to concise verbs/icons/colors, dedupe
    `X (X)`, and render amounts/life deltas (`-3 life (37)`), card links via
    `ProseText`;
  - group consecutive events by round/turn/phase (headers carry the time; rows use
    hover titles) and optionally club repeated engine chatter;
  - disable the Plays/All toggle while a specific type filter bypasses it.
- **C2 — Event extraction specificity (engine boundary)**:
  - amounts today exist only for life/damage (`extract_new_events` does not populate
    `amount` for counters, tokens, or card counts); extension belongs in C2, so C1
    lines stay count-free for those kinds;
  - improve `RawGameEvent`/`extract_new_events` summaries where the engine exposes
    detail (zone from/to, spell cast vs stack add, targets, source/object dedupe);
  - consider dropping/flagging step markers at extraction or keeping them tagged
    rather than emitted as ordinary rows; preserve raw kind/fields for archives/replay;
  - tests for summary formatting and amount extraction.

C1 is a quick visible win; C2 only if C1 exposes missing information. Both can land in
one PR if C2 stays small.

## Proposed PR sequence

1. **Compact action log C1** (fast, low-risk UI win; can add C2 in the same PR if small).
2. **Admin table talk A** (core author model + store migration + admin route + Talk
   composer; design above).
3. **Table-talk voices B1** (browser TTS MVP), then **B2** (server TTS provider/audio
   cache) once provider/quality is chosen.
4. **B3/C2** follow-ups as needed.

C1 is implemented on branch `agent-knights-table-talk-and-log` (including the closed
`HistoryEventCategory` boundary).

Each PR gets its own worktree/branch off `origin/main`; this note can travel with the
first PR or stay as the historical planning artifact.
