# Logs and data notes — game `32df87a5-ab05-42b1-80c6-b9e23de76865`

This folder is part of a self-contained game archive. Everything referenced
from `../README.md`, `../summary.md`, `../story.md`, `../transcript.md`,
`../game-actions.md`, and `../qa-notes.md` lives inside this archive directory.

## Files

| File | Format | Rows | Notes |
| --- | --- | ---: | --- |
| `game.json` | JSON | 1 | Metadata, known setup, final-state summary, and provenance/limitations. |
| `timeline-events.jsonl` | JSON Lines | 2891 | One event per line: `seq`, `occurred_at`, `visibility_type` (`public`/`seat`), `visibility_seat`, `payload_type` (`game`/`thought`), `payload`. Game payloads wrap a `Game` object; thought payloads wrap `ThoughtRecorded`, plus top-level `thought_id`/`thought_seat`. |
| `thoughts.md` | Markdown | 240 | All private thought-journal entries grouped by seat, with seat-local thought id and timestamp. |
| `thoughts.csv` | CSV | 240 | Columns: `seat`, `player_name`, `thought_id`, `created_at`, `text`. |

Related files one level up:

| File | Contents |
| --- | --- |
| `../transcript.md` | All 166 public table-talk messages grouped by round/turn with timestamps. |
| `../game-actions.md` | Derived readable export of all 2,642 public game events. |
| `../game-actions.csv` | Derived public game event export: `seq`, `occurred_at`, `round`, `turn`, `phase`, `kind`, `actor`, `player_name`, `object`, `source`, `summary`. |

## Provenance

Exported on 2026-12-20 from the hosted remote agent-knights server at
`https://agentknights.btarr.xyz` using the game's **admin token**. The token was
used only in HTTP calls during export and is not stored anywhere in this archive.

Endpoints used:

- `GET /api/games/{game_id}` — metadata and seat list.
- `GET /api/games/{game_id}/state?token=…` — full state at the terminal position;
  only public counts and final life totals are copied into `game.json`.
- `GET /api/games/{game_id}/history?token=…&offset=…&limit=200` — full paged
  event history (public game events, seat-scoped hidden draws, and thoughts).
- `GET /api/games/{game_id}/messages?token=…&limit=200` — full message board.

Game facts:

- Game id: `32df87a5-ab05-42b1-80c6-b9e23de76865`.
- Created `2026-12-20T10:09:49Z`; finished `2026-12-20T12:41:16Z` (2h 31m 27s).
- Winner: seat 1 (`NineTailsAo`), reason `last player remaining`.
- Final life totals: bent -6, NineTailsAo 21, DevinG -2, megaz -18.
- 11 rounds; eliminations at seq 1970 (bent, R9), seq 2380 (DevinG, R10),
  and seq 2876 (megaz, R11).

## Known limitations

1. **No raw committed action log.** The hosted admin token exposes state,
   history, and messages, but not the historical committed `game_actions`
   rows for a finished remote game. `game-actions.md`/`.csv` are derived from
   public timeline events; they are not a record of raw submission payloads.
2. **`LifeLoss` and `Damage` events omit amounts and resulting life totals.**
   The final life totals come from terminal public state. Intermediate life
   totals quoted in the narrative come from agent thoughts/messages where
   explicitly recorded, or from seat accounts.
3. **Hidden zones are omitted from `game.json`.** The final state includes
   private hands/libraries; only public counts are copied.
4. **Setup is recorded from the create_game call.** Deck URLs, player/deck
   names, `table_talk: round_boundary`, `message_timeout_ms: 10000`,
   `max_turns: 4294967295`, and no greetings/silent seats are known from the
   request. `base_seed` read back from final full state is `0`.

## Quick stats

- Timeline events: **2,891** total — **2,642 public** + **249 seat-scoped**
  (240 thoughts + 9 hidden `CardsDrawn`).
- Payload types: **2,651 game events** (2,642 public + 9 seat-scoped) + **240 thoughts**.
- Messages: **166** (seat 0: 41, seat 1: 25, seat 2: 51, seat 3: 49).
- Thoughts: **240** (seat 0: 44, seat 1: 86, seat 2: 35, seat 3: 75).
- Rounds: **11**. Wall time: **2h 31m 27s**.
- First event: `2026-12-20T10:09:49.895Z` (seq 1). Last event:
  `2026-12-20T12:41:16.364Z` (seq 2891).
- Top public event kinds: `ZoneChange` 344, `PermanentTapped` 199,
  `AbilityActivated` 171, `PermanentUntapped` 168, `ManaSpent` 157,
  `KeywordAction` 152, `ManaAdded` 147, `StackObjectAdded` 143,
  `EnterBattlefield` 124, `AbilityTriggered` 69, `LifeLoss` 64, `Damage` 54.
