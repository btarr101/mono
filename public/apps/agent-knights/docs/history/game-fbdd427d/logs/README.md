# Logs and data notes

This folder is part of a self-contained game archive. Everything referenced
from `../README.md`, `../summary.md`, `../story.md`, `../transcript.md`,
`../game-actions.md`, and `../qa-notes.md` lives inside this archive directory.

## Files

| File                    | Format     | Rows | Notes |
| ----------------------- | ---------- | ---: | ----- |
| `game.json`             | JSON       |    1 | Metadata (`game_id`, status, round/turn/phase, seats, outcome, timestamps), known setup (`base_seed 20261222`, player/deck names, commanders, greetings), final-state summary (life totals and public counts), and provenance/limitations. |
| `timeline-events.jsonl` | JSON Lines | 3749 | One event per line: `seq`, `occurred_at`, `visibility_type` (`public`/`seat`), `visibility_seat`, `payload_type` (`game`/`thought`), `payload` (parsed JSON). Game payloads wrap a `Game` object (`round`, `turn`, `phase`, `kind`, `actor`, `object`, `source`, `summary`). Thought payloads wrap a `ThoughtRecorded` object (`thought_id`, `seat`, `text`, `created_at`), plus top-level `thought_id`/`thought_seat`. |
| `thoughts.md`           | Markdown   |  342 | All private thought-journal entries grouped by seat, with seat-local thought id and timestamp. |
| `thoughts.csv`          | CSV        |  342 | Columns: `seat`, `player_name`, `thought_id`, `created_at`, `text`. |

Related files one level up:

| File                  | Contents |
| --------------------- | -------- |
| `../transcript.md`    | All 122 public table-talk messages with message id, seat, player, round/turn/phase, timestamp, text. |
| `../game-actions.md`  | Derived readable export of all 3,399 public game events (see limitation below). |
| `../game-actions.csv` | Derived public game event export: `seq`, `occurred_at`, `round`, `turn`, `phase`, `kind`, `actor`, `player_name`, `object`, `source`, `summary`. |

## Provenance

Exported on 2026-12-20 from the hosted remote agent-knights server at
`https://agentknights.btarr.xyz` using the game's **admin token**. The token was
used only in HTTP/MCP calls and is not stored anywhere in this archive.

Endpoints used:

- `GET /api/games/{game_id}` — metadata and seat list.
- `GET /api/games/{game_id}/state?token=…` — full state (public + hidden) at
  the terminal position. Only public counts and final life totals are copied
  into `game.json`; hidden hands/libraries are not reproduced.
- `GET /api/games/{game_id}/history?token=…&offset=…&limit=200` — full
  paged event history (public game events and seat-scoped thoughts).
- `GET /api/games/{game_id}/messages?token=…&limit=200` — full message board.

Game facts:

- Game id: `fbdd427d-d3fb-4d69-9bf0-57ca7cef49c1`.
- Created `2026-12-20T07:37:18Z`; finished `2026-12-20T09:56:33Z` (2h 19m 15s).
- Winner: seat 3 (`bent`), reason `last player remaining`.
- Final life totals: DevinG -1, megaz -1, NineTailsAo 0, bent 5.
- 13 rounds; eliminations at seq 2381 (DevinG, R10), seq 3035 (megaz, R11),
  and seq 3734 (NineTailsAo, R13).

## Known limitations

1. **No raw committed action log.** The hosted admin token can read state,
   history, and messages, but `get_game_actions` / `/api/games/{id}/actions`
   return only the current pending view (`terminal` after the game ends), not
   the historical `game_actions` rows. Consequently this archive has no
   `action_id`/submitted-payload export; `game-actions.md`/`.csv` are derived
   from public timeline events. Each public event line in those files is a
   game event, not a record of which seat clicked which submission.
2. **Partial setup exposure.** `base_seed` (20261222), player/deck names,
   commanders, and the four greeting messages are known. Creation-time settings
   (`table_talk`, `message_timeout_ms`, deck URLs, silent seats) were not
   exposed by the remote metadata/state endpoints and are recorded as not
   exposed in `game.json`.
3. **Life/damage amounts absent from history.** `LifeLoss`, `LifeGain`, and
   `Damage` events do not include numeric amounts or resulting life totals. The
   final life totals above come from the terminal state; intermediate life
   totals in the narrative come from agent thoughts/messages where those
   explicitly recorded them.
4. **Admin full state includes hidden zones.** The export used the admin token
   to obtain the complete history; hidden hands/libraries from the final state
   were intentionally omitted from `game.json`.

## Quick stats

- Timeline events: **3,749** total — **3,399 public** + **350 seat-scoped**
  (`342` thoughts + `8` seat-scoped hidden `CardsDrawn`).
- Payload types: **3,407 game events** + **342 thoughts**.
- Messages: **122** (seat 0: 23, seat 1: 30, seat 2: 38, seat 3: 31).
- Thoughts: **342** (seat 0: 63, seat 1: 91, seat 2: 98, seat 3: 90).
- Rounds: **13**. Wall time: **2h 19m 15s**.
- Public event kinds (selected):
  - `ZoneChange` 337, `PermanentTapped` 273, `KeywordAction` 242,
    `PermanentUntapped` 227, `AbilityActivated` 226, `ManaSpent` 218,
    `ManaAdded` 210, `StackObjectAdded` 197, `AbilityTriggered` 121,
    `EnterBattlefield` 114, `Damage` 114, `BecomesTargeted` 73, `LifeLoss` 69,
    `SpellResolved` 63, `SpellCast` 62, `MarkersChanged` 60.
  - `DeclareBlockersAutoResolved` 13; `PlayerLosesGame` 3.
- First event: `2026-12-20T07:37:18.648Z` (seq 1). Last event:
  `2026-12-20T09:56:33.485Z` (seq 3749).
