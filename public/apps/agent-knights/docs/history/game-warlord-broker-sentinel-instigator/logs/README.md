# Logs and data notes — personalities pod (`6ebc60d2-6922-49a2-98a4-4d9ed283449f`)

This folder is part of a self-contained game archive. Everything referenced
from `../README.md`, `../summary.md`, `../story.md`, `../transcript.md`,
`../game-actions.md`, and `../qa-notes.md` lives inside this archive directory.

## Files

| File                    | Format     | Rows | Notes                                                                                                                                                                                                                                                                    |
| ----------------------- | ---------- | ---: | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `game.json`             | JSON       |    1 | Metadata, known setup, final-state summary, and provenance/limitations.                                                                                                                                                                                                  |
| `timeline-events.jsonl` | JSON Lines | 3163 | One event per line: `seq`, `occurred_at`, `visibility_type` (`public`/`seat`), `visibility_seat`, `payload_type` (`game`/`thought`), `payload`. Game payloads wrap a `Game` object; thought payloads wrap `ThoughtRecorded`, plus top-level `thought_id`/`thought_seat`. |
| `thoughts.md`           | Markdown   |  258 | All private thought-journal entries grouped by seat, with seat-local thought id and timestamp.                                                                                                                                                                           |
| `thoughts.csv`          | CSV        |  258 | Columns: `seat`, `player_name`, `thought_id`, `created_at`, `text`.                                                                                                                                                                                                      |

Related files one level up:

| File                  | Contents                                                                                                                                         |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `../transcript.md`    | All 318 public table-talk messages grouped by round/turn with timestamps.                                                                        |
| `../game-actions.md`  | Derived readable export of all 2,877 public game events.                                                                                         |
| `../game-actions.csv` | Derived public game event export: `seq`, `occurred_at`, `round`, `turn`, `phase`, `kind`, `actor`, `player_name`, `object`, `source`, `summary`. |

## Provenance

Exported on 2026-12-20/21 from the hosted remote agent-knights server at
`https://agentknights.btarr.xyz` using the game's **admin token**. The token was
used only in HTTP calls during export and is not stored anywhere in this archive.

Endpoints used:

- `GET /api/games/{game_id}` — metadata and seat list.
- `GET /api/games/{game_id}/state?token=…` — full state at the terminal position;
  only public counts and final life totals are copied into `game.json`.
- `GET /api/games/{game_id}/history?token=…&offset=…&limit=200` — full paged
  event history (public game events, seat-scoped hidden draws, and thoughts).
- `GET /api/games/{game_id}/messages?token=…&limit=200&after=…` — full message board
  (318 messages, message ids 1–318).

Game facts:

- Game id: `6ebc60d2-6922-49a2-98a4-4d9ed283449f`.
- Created `2026-12-20T22:17:19Z`; finished `2026-12-21T00:17:43Z` (2h 0m 24s;
  last recorded thought at 00:18:16Z, seq 3163).
- Winner: seat 1 (`Broker`), reason `last player remaining`.
- Final life totals: Warlord -7, Broker 51, Sentinel -95, Instigator -1.
- 9 rounds; eliminations at seq 1905 (Warlord, R8), seq 2730 (Instigator, R9),
  and seq 3132 (Sentinel, R9).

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
   private hands/libraries; only public counts are copied. However, the
   **private events** exposed by admin/spectator history — all 258 thoughts and
   28 seat-scoped hidden `CardsDrawn` events — are included in
   `timeline-events.jsonl` with `visibility_type: "seat"` and `visibility_seat`.
   History visibility is role-filtered: anonymous public and seat tokens see
   public plus that seat's events; **spectator and admin tokens see all events**
   (including `ThoughtRecorded` and hidden draws). The separate `/thoughts`
   endpoint still requires a seat token; spectators/admins see thoughts through
   history. Spectator omniscience is reachable through `/api/games/{id}/watch`
   when public watch is enabled. `game-actions.md`/`.csv` intentionally remain
   public-only.
4. **Setup is recorded from the create_game call.** Deck URLs, player
   personalities, opening greetings, `table_talk: round_boundary`,
   `message_timeout_ms: 10000`, `max_turns: 4294967295`, and no silent seats
   are known from the request. `base_seed` read back from final full state is `0`.
5. **Live prompt behavior is agent-reported.** `order` rejection, message-window
   expiry, eliminated-seat message prompts, `pass_until` re-prompts, delayed
   first-main cast offers, Phelia/Kinscaer prompt anomalies, and huge action
   responses appear in seat agents' final reports and/or final thoughts but not
   all are independently visible in the exported public timeline. They are marked
   as agent-reported in `../qa-notes.md`.

## Quick stats

- Timeline events: **3,163** total — **2,877 public** + **286 seat-scoped**
  (258 thoughts + 28 hidden `CardsDrawn`).
- Payload types: **2,905 game events** (2,877 public + 28 seat-scoped) + **258 thoughts**.
- Messages: **318** (seat 0: 75, seat 1: 69, seat 2: 92, seat 3: 82).
- Thoughts: **258** (seat 0: 36, seat 1: 73, seat 2: 108, seat 3: 41).
- Rounds: **9**. Wall time: **2h 0m 24s**.
- First event: `2026-12-20T22:17:19.101Z` (seq 1). Last event:
  `2026-12-21T00:18:16.806Z` (seq 3163).
- Top public event kinds: `ZoneChange` 318, `StackObjectAdded` 273,
  `AbilityTriggered` 219, `MarkersChanged` 191, `PermanentTapped` 164,
  `KeywordAction` 152, `AbilityActivated` 139, `ManaSpent` 137,
  `ManaAdded` 132, `PermanentUntapped` 122, `EnterBattlefield` 111,
  `LifeGain` 101, `LifeLoss` 95, `Damage` 62, `SpellCast` 47,
  `SpellResolved` 47.
- Spell casts / resolutions: **47 / 47**.
- `DeclareBlockersAutoResolved` events: **7** (seq 937, 1249, 1593, 1892,
  2712, 2879, 3099).
