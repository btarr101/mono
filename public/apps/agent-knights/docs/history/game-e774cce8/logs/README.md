# Logs and data notes

This folder is part of a self-contained game archive. Everything referenced
from `../README.md`, `../summary.md`, `../story.md`, `../transcript.md`,
`../game-actions.md`, and `../qa-notes.md` lives inside this archive directory.

## Files

| File                    | Format     | Rows | Notes                                                                                                                                                                                                                                                                                                                                                          |
| ----------------------- | ---------- | ---: | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `game.json`             | JSON       |    1 | Full persisted game record: `metadata` (status, round/turn/phase, seats, outcome, timestamps) and `setup` (player names, deck names, seed 20261221, table_talk `round_boundary`, message_timeout_ms 10000, greetings, silent_seats, decks).                                                                                                                    |
| `timeline-events.jsonl` | JSON Lines | 2617 | One event per line: `seq`, `occurred_at`, `visibility_type` (`public`/`seat`), `visibility_seat`, `payload_type` (`game`/`thought`), `payload` (parsed JSON; game events contain a `Game` object with `round`, `turn`, `phase`, `kind`, `actor`, `object`, `source`, `summary`), plus `thought_id`/`thought_seat` for thoughts. 2353 public + 264 seat-scoped. |
| `thoughts.md`           | Markdown   |  261 | All private thought-journal entries grouped by seat, with seat-local thought id and timestamp.                                                                                                                                                                                                                                                                 |
| `thoughts.csv`          | CSV        |  261 | Columns: `seat`, `player_name`, `thought_id`, `created_at`, `text`.                                                                                                                                                                                                                                                                                            |

Related files one level up:

| File                  | Contents                                                                                        |
| --------------------- | ----------------------------------------------------------------------------------------------- |
| `../transcript.md`    | 260 public table-talk messages with message id, seat, player, round/turn/phase, timestamp, text |
| `../game-actions.md`  | All 906 committed actions in human-readable form (seq, UTC, seat, player, summarized payload)   |
| `../game-actions.csv` | Raw action export: `seq`, `seat`, `player_name`, `committed_at`, `action_id`, `payload_json`    |

## Provenance

Exported on 2026-12-20 from the live server SQLite store used for the game:

- Tables: `games`, `game_actions`, `messages`, `thoughts`, `timeline_events`.
- Game id: `e774cce8-6c47-4b73-bb6b-67cacfcd16d8`.
- Game created `2026-12-20T01:08:31Z`; finished `2026-12-20T06:05:52Z`.
- Winner: seat 2 (NineTailsAo), reason `last player remaining`; final life totals:
  seat 0 DevinG -4, seat 1 megaz -1, seat 2 NineTailsAo 17, seat 3 bent -18.

## Quick stats

- Press `game_actions`: 906 (Priority 554, PassUntil 134, Boolean 71,
  ManaPayment 43, Objects 42, Attackers 25, Targets 19, Options 9, Blockers 7,
  other 2).
- Messages: 260 (seat 0: 51, seat 1: 84, seat 2: 66, seat 3: 59).
- Thoughts: 261 (seat 0: 39, seat 1: 53, seat 2: 106, seat 3: 63).
- Timeline events: 2617 (2353 public, 264 seat-scoped).
