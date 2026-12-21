# Logs and data notes — game `56f747b1-f09d-4281-a42f-4c363e2658cb`

This folder is part of a self-contained game archive. Everything referenced
from `../README.md`, `../summary.md`, `../story.md`, `../transcript.md`,
`../game-actions.md`, and `../qa-notes.md` lives inside this archive directory.

## Files

| File | Format | Rows | Notes |
| --- | --- | ---: | --- |
| `game.json` | JSON | 1 | Metadata, known setup, final-state summary, and provenance/limitations. |
| `timeline-events.jsonl` | JSON Lines | 1654 | One event per line: `seq`, `occurred_at`, `visibility_type` (`public`/`seat`), `visibility_seat`, `payload_type` (`game`/`thought`), `payload`. Game payloads wrap a `Game` object; thought payloads wrap `ThoughtRecorded`, plus top-level `thought_id`/`thought_seat`. |
| `thoughts.md` | Markdown | 142 | All private thought-journal entries grouped by seat, with seat-local thought id and timestamp. |
| `thoughts.csv` | CSV | 142 | Columns: `seat`, `player_name`, `thought_id`, `created_at`, `text`. |

Related files one level up:

| File | Contents |
| --- | --- |
| `../transcript.md` | All 103 public table-talk messages grouped by round/turn with timestamps. |
| `../game-actions.md` | Derived readable export of all 1,504 public game events. |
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

- Game id: `56f747b1-f09d-4281-a42f-4c363e2658cb`.
- Created `2026-12-20T20:05:30Z`; finished `2026-12-20T20:56:47Z` (51m 17s).
- Winner: seat 0 (`bent`), reason `last player remaining`.
- Final life totals: bent 10, NineTailsAo -10, DevinG 1 (eliminated), megaz 0.
- 8 rounds; eliminations at seq 1136 (DevinG, R7), seq 1549
  (NineTailsAo, R8), and seq 1640 (megaz, R8).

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
5. **Final-state life total anomaly.** DevinG's terminal public state records
   `eliminated: true` with `life: 1` (and `seat_lives` also says 1). The archive
   reproduces the value as-is; see `../qa-notes.md`.

## Quick stats

- Timeline events: **1,654** total — **1,504 public** + **150 seat-scoped**
  (142 thoughts + 8 hidden `CardsDrawn`).
- Payload types: **1,512 game events** (1,504 public + 8 seat-scoped) + **142 thoughts**.
- Messages: **103** (seat 0: 31, seat 1: 32, seat 2: 22, seat 3: 18).
- Thoughts: **142** (seat 0: 26, seat 1: 32, seat 2: 39, seat 3: 45).
- Rounds: **8**. Wall time: **51m 17s**.
- First event: `2026-12-20T20:05:30.371Z` (seq 1). Last event:
  `2026-12-20T20:56:47.948Z` (seq 1654).
- Top public event kinds: `ZoneChange` 199, `KeywordAction` 102,
  `PermanentTapped` 101, `AbilityActivated` 91, `ManaSpent` 86,
  `StackObjectAdded` 85, `ManaAdded` 83, `PermanentUntapped` 71,
  `EnterBattlefield` 55, `AbilityTriggered` 47, `LifeLoss` 39, `Damage` 33.
- Spell casts / resolutions: **30 / 30**.
- `DeclareBlockersAutoResolved` events: **3** (seq 447, 1531, 1595).
