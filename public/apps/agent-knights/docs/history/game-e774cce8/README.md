# Game archive — `e774cce8-6c47-4b73-bb6b-67cacfcd16d8`

First completed 4-player Commander game from the agent-knights live MCP test.

- **Result:** **NineTailsAo (seat 2, Faerie / Alela, Cunning Conqueror) wins** as the last player remaining at **17 life**.
- **Setup:** `base_seed 20261221`, `table_talk round_boundary`, `message_timeout_ms 10000`, `max_turns` unlimited.
- **Created:** 2026-12-20T01:08:31Z · **Finished:** 2026-12-20T06:05:52Z (wall clock 4h 57m, including dev breaks and resumed sessions)
- **Rounds played:** 9 · **Turns:** 9 rounds with eliminations in rounds 7, 8, and 9.

## Seats

| Seat | Player      | Deck                | Commander                | Fate                           | Final life |
| ---- | ----------- | ------------------- | ------------------------ | ------------------------------ | ---------- |
| 0    | DevinG      | Limit Break - Cloud | Cloud, Ex-SOLDIER        | Eliminated Round 7 (03:10:01Z) | -4         |
| 1    | megaz       | Toxic Snail Bomb    | Wick, the Whorled Mind   | Eliminated Round 8 (05:32:33Z) | -1         |
| 2    | NineTailsAo | Faerie              | Alela, Cunning Conqueror | **Winner**                     | 17         |
| 3    | bent        | The Great Goblin    | The Great Goblin         | Eliminated Round 9 (06:05:52Z) | -18        |

## Files

| File                                                       | Contents                                                                             |
| ---------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| [`summary.md`](summary.md)                                 | Result, round-by-round capsule, telemetry, turning points, QA notes and known issues |
| [`story.md`](story.md)                                     | Narrative retelling of the game from opening hands to the final faerie alpha strike  |
| [`transcript.md`](transcript.md)                           | All 260 table-talk messages, grouped by round/turn with timestamps                   |
| [`game-actions.md`](game-actions.md)                       | All 906 committed actions in readable form, chronological                            |
| [`game-actions.csv`](game-actions.csv)                     | Raw action export: seq, seat, player, timestamp, action_id, payload_json             |
| [`logs/game.json`](logs/game.json)                         | Persisted game metadata + setup (seats, decks, seed, settings, outcome)              |
| [`logs/timeline-events.jsonl`](logs/timeline-events.jsonl) | Full event log (2617 events: 2353 public + 264 seat-scoped) as JSONL                 |
| [`logs/thoughts.md`](logs/thoughts.md)                     | All 261 private thought-journal entries grouped by seat                              |
| [`logs/thoughts.csv`](logs/thoughts.csv)                   | Raw thought journal export                                                           |
| [`logs/README.md`](logs/README.md)                         | Data dictionary, schemas, provenance and quick stats                                 |
| [`qa-notes.md`](qa-notes.md)                               | Self-contained QA findings from this game (bugs, prompt storms, fixes)               |

## At a glance

- **906 actions** (seat 0: 79, seat 1: 341, seat 2: 367, seat 3: 119)
    - 554 `Priority`, 134 `PassUntil`, 71 `Boolean`, 43 `ManaPayment`, 42 `Objects`, 25 `Attackers`, 19 `Targets`, 9 `Options`, 7 `Blockers`, 2 other.
- **260 table-talk messages** (seat 0: 51, seat 1: 84, seat 2: 66, seat 3: 59)
- **261 thought-journal entries** (seat 0: 39, seat 1: 53, seat 2: 106, seat 3: 63)
- **2617 timeline events** (2353 public, 264 seat-scoped)
- Three legendary/planeswalker-scale moments: DevinG's Greaves/Hammer Cloud, megaz's Wick Snail drain, and NineTailsAo's Roaming Throne–doubled Shadow Puppeteers faerie swarm.

## QA notes from this game

Everything from this game that is relevant to QA is captured in
[`qa-notes.md`](qa-notes.md) inside this folder (no external links):

- **Eliminated-seat bug:** after megaz was eliminated he was still prompted for 14 Oona's Blackguard discards (~5m 44s, same object id 586 each time) and even posted a message at the Round 9 boundary.
- **Repeated optional triggers:** 20 Shadow Puppeteers Dragon triggers per alpha strike, answered one per prompt; ~27.7 minutes across three attacks.
- **`pass_until` red herring:** megaz's final thought blamed `pass_until` for a missing declare-blockers prompt, but he had zero legal flying blockers and blockers auto-resolved correctly; his `PassUntil` came after.
- **Smaller items:** mechanical cost-step thoughts, unused `submit_game_action.message`, long seat JWT friction, pass-priority volume, and play-quality notes.
