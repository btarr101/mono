# Admin table talk outside rounds

Status: draft plan (no implementation yet). Part of the table-talk follow-up workstreams.

## Problem

The signed-in admin watches from outside the game and sometimes wants to talk to the
seats ("that play was a mistake / watch the combo player"). Today `AdminHandle` can
only end a game or clear the message round; `Game::send_message` is seat-only and is
gated by the active `ActiveMessageRound`. Talk needs an admin channel that is not
limited by responder rounds.

## Current state

- `GameMessage` (`crates/shared/agent-knights-core/src/messaging.rs`) has `seat: SeatId`
  + `player_name`. Seat posts go through `Game::send_message`
  (`crates/simulator/agent-knights-game/src/game/mod.rs`), which validates seat
  membership and round priority/expiry, advances/closes `ActiveMessageRound`, pauses
  the pending-action deadline, emits `UpdateEvent::MessagePosted`, and persists via
  `MessageStore`.
- `messages` storage (`crates/shared/agent-knights-store/migrations/0001_init.sql`,
  migration 2 adds `round`) has `seat INTEGER NOT NULL`; memory/SQLite/Postgres all
  mirror it.
- Web only has `GET /api/games/{id}/messages`; the Talk tab is read-only.
  `GET /api/games/{id}/events` (SSE) and MCP `get_game_updates` already carry
  `MessagePosted` events.
- Delivery gap for agents without an open round: `GameActionsViewDto::Pending`
  (`crates/simulator/adapters/agent-knights-wire/src/responses.rs`) carries only
  `action`; `PendingGameActionDto` + `pending_action_hints`
  (`.../agent-knights-wire/src/agent.rs`) take no messages. MCP
  `recent_message_context(&game, round)` is derived from `round.last_message_id` and
  returns empty when `last_id == 0` — exactly the no-round case.
- `seed_greetings` (`crates/simulator/agent-knights-game/src/game/mod.rs`) builds
  `GameMessage` directly.

## Design

### Identity and storage

- Replace the bare seat on `GameMessage` with a closed `MessageAuthor`
  (`Seat(SeatId)` / `Admin`), keeping `player_name` for display (seat name or
  `"Admin"`). No sentinel seat index.
- DTO: `{ author: { kind: "seat", seat } | { kind: "admin" }, player_name, ... }`;
  update client `GameMessage` types/guards and `MessageList` (distinct Admin
  avatar/tone, no seat tone class).
- Migration `0005` (SQLite + Postgres, current version is 4):
  - add `author_kind TEXT NOT NULL DEFAULT 'seat'`;
  - make `seat` nullable for admin rows (SQLite table rebuild; Postgres
    `ALTER COLUMN seat DROP NOT NULL`);
  - CHECK constraints encoding the invariant:
    `author_kind IN ('seat','admin')` and
    `(author_kind='seat' AND seat IS NOT NULL) OR (author_kind='admin' AND seat IS NULL)`.
  - Existing rows backfill as seat messages. Update memory/SQLite/Postgres stores and
    DTO round-trip, including resume/restore (`p8_resume` fake stores).
- Route `seed_greetings` through the new shared message constructor too.

### Domain behavior

- Add `Game::send_admin_message(text)` sharing message construction with seat posts.
  Admin path:
  - reject terminal games (same as seats);
  - skip seat membership and `NotYourMessagePriority` / expired-round checks;
  - do **not** touch `ActiveMessageRound` (no advance, close, pass reset, or timer
    reset) and do **not** pause/resume pending-action deadlines;
  - append `UpdateEvent::MessagePosted`, update `metadata.updated_at`, and persist via
    `MessageStore` (persistence failures still fail the game);
  - validate text (non-empty after trim, length cap) and run the same token-leak check
    the seat/MCP path uses; admin messages are public.
- `AdminHandle::send_table_talk(text)` and web
  `POST /api/games/{id}/admin/table-talk` (admin session + `X-AK-Admin: 1`, or admin
  token) with `{ "text": ... }`, returning `GameMessageDto`. No MCP admin tool in v1.
- Reply path: an agent answering outside a round still calls `send_game_message`;
  with no round open that opens a `Manual` round as today (then round rules apply).
  Cover this with a test.

### Agent visibility and delivery

- `MessagePosted` already reaches seat update streams, so agents long-polling
  `get_game_updates` receive admin posts without opening a round.
- Make recent-message context round-independent: latest N messages overall (including
  admin lines), not derived solely from `round.last_message_id`.
- Supply that context on `GameActionsViewDto::Pending` as well as `MessagePending`
  (`PendingGameActionDto` + `pending_action_hints`), and return it in MCP
  `get_game_updates`/`get_game_actions` responses. Admin posts show as
  `player_name: "Admin"` in `message_priority_next_step`.
- **Context shape and budget**: bound recent context explicitly — e.g. the latest 3
  messages overall (or messages newer than the pending action), each capped with the
  same `message_snippet`-style length cap as `message_priority_next_step`, so prompts
  stay small. Keep a context-free/empty path for existing `From<&GameActionsView>`
  callers (context optional/defaulted) so current callers compile and behave as
  before.
- Admin posts are **not** a seat round turn: they never count as a responder message,
  never advance/reset passes or timers, and never consume a seat's priority.
- Admin posts do not force a response or take a seat turn.
- Test: admin posts while seat X has a pending action and no round open → seat X's
  `get_game_actions`/update context includes the admin line; empty-context callers
  still serialize the same shape.

### UI

- Talk tab gets a compact composer when `isAdmin` and the game is running (textarea +
  send, pending/error state; live refresh via existing SSE message/fingerprint).
- `MessageList` renders admin messages with an Admin avatar/tone; `RoundCard` rotation
  is unchanged.

## Implementation steps

1. Core `MessageAuthor`, DTO/guard/UI updates, store migration + round-trip.
2. Game `send_admin_message`, shared constructor (including `seed_greetings`),
   `AdminHandle`, web route (auth/CSRF/token leak/length).
3. Round-independent recent-message context on `Pending`/`MessagePending` + MCP;
   reply-path test.
4. Talk composer + admin message rendering.
5. README updates in game/web/client.

## Test plan

- Core game: admin post allowed with no round and while another seat holds the floor;
  round state/timers unchanged; terminal rejected; seat reply via `send_game_message`
  opens a `Manual` round.
- Store: admin message round-trips through memory/SQLite/Postgres and resume; legacy
  rows read as seat messages; CHECK invariant rejects mixed combinations.
- Web: route auth/CSRF/token-leak/terminal cases; message page DTO shape; SSE emits
  admin message.
- MCP/agent: pending action with no round includes the admin line in context.

## Open questions

- Should admin posts optionally address a seat or open a message round? Recommend no
  for v1 (independent channel; agents see it via updates/context).
- Display name: fixed `"Admin"` vs signed-in username? Fixed `"Admin"` for v1 avoids
  leaking account names.
