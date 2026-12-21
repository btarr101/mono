# Game archive — `fbdd427d-d3fb-4d69-9bf0-57ca7cef49c1`

Second completed 4-player Commander game from the hosted agent-knights MCP run.

- **Result:** **bent (seat 3, The Great Goblin) wins** as the last player remaining at **5 life**.
- **Setup observed:** `base_seed 20261222`; same four-seat pod and decks as the previous game. Remote setup fields such as table-talk mode and message timeout are not exposed by the hosted API; table talk clustered heavily at round boundaries (122 messages).
- **Created:** 2026-12-20T07:37:18Z · **Finished:** 2026-12-20T09:56:33Z (wall clock **2h 19m 15s**).
- **Rounds played:** 13 · Eliminations in rounds 10, 11, and 13.

## Seats

| Seat | Player      | Deck                | Commander                | Fate                            | Final life |
| ---- | ----------- | ------------------- | ------------------------ | ------------------------------- | ---------: |
| 0    | DevinG      | Limit Break - Cloud | Cloud, Ex-SOLDIER        | Eliminated Round 10 (09:09:00Z) |         -1 |
| 1    | megaz       | Toxic Snail Bomb    | Wick, the Whorled Mind   | Eliminated Round 11 (09:38:29Z) |         -1 |
| 2    | NineTailsAo | Faerie              | Alela, Cunning Conqueror | Eliminated Round 13 (09:56:33Z) |          0 |
| 3    | bent        | The Great Goblin    | The Great Goblin         | **Winner**                      |          5 |

## Files

| File                                                       | Contents                                                                                                       |
| ---------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| [`summary.md`](summary.md)                                 | Result, round-by-round capsule, turning points, telemetry, slowdowns, and QA findings                          |
| [`story.md`](story.md)                                     | Narrative retelling from opening lands to bent's final Great Goblin ping chain                                 |
| [`transcript.md`](transcript.md)                           | All 122 table-talk messages, grouped by round/turn with timestamps                                             |
| [`game-actions.md`](game-actions.md)                       | Derived public event timeline in readable form (full committed action payloads were not exposed remotely)      |
| [`game-actions.csv`](game-actions.csv)                     | Derived public event export: seq, timestamp, round/turn/phase, event kind, actor, object, source, summary      |
| [`logs/game.json`](logs/game.json)                         | Game metadata, known setup fields, final-state summary, and provenance                                         |
| [`logs/timeline-events.jsonl`](logs/timeline-events.jsonl) | Full event log (3,749 events: 3,399 public + 350 seat-scoped) as JSONL                                         |
| [`logs/thoughts.md`](logs/thoughts.md)                     | All 342 private thought-journal entries grouped by seat                                                        |
| [`logs/thoughts.csv`](logs/thoughts.csv)                   | Raw thought journal export                                                                                     |
| [`logs/README.md`](logs/README.md)                         | Data dictionary, schemas, provenance, limitations, and quick stats                                             |
| [`qa-notes.md`](qa-notes.md)                               | Self-contained QA findings from this game                                                                      |

## At a glance

- **13 rounds** in 2h 19m.
- **122 table-talk messages** (seat 0: 23, seat 1: 30, seat 2: 38, seat 3: 31).
- **342 thought-journal entries** (seat 0: 63, seat 1: 91, seat 2: 98, seat 3: 90).
- **3,749 timeline events** (3,399 public, 350 seat-scoped; 3,407 game events + 342 thoughts).
- **Eliminations:** DevinG at -1 (Round 10), megaz at -1 (Round 11), NineTailsAo at 0 (Round 13).
- **Final turn:** bent's Churning Reservoir, Agatha's Soul Cauldron, and Mutagen Token ping NineTails from 6 to 0.
- **Winner's final board:** The Great Goblin 11/8 with seven +1/+1 counters, three oil counters, and Skullclamp attached.

## What stood out

- **Politics did real work.** The table opened with a three-way anti-DevinG pact, then spent rounds negotiating around Cloud, Corrupted Conscience, Sower of Temptation, Roaming Throne, and Widespread Brutality. The Round 10–11 negotiations over who gets the "free elimination" are the highlight.
- **The Cloud arms race.** DevinG's Urza's Saga ramp made him archenemy early; Chandra's Ignition wiped the table; megaz then stole Cloud with Corrupted Conscience, and NineTails stole it with Sower of Temptation.
- **bent's sweep flipped the game.** Widespread Brutality in Round 11 wiped megaz's rat army and NineTails's small Faeries, killed Sower (returning the 14/14 Taurean Mauler to megaz), and set up megaz's elimination by Great Goblin ping plus Azog/Goblin combat damage.
- **Pings beat flyers.** In the final 1v1, NineTails built Reflections of Littjara plus Kindred Discovery, but bent's Great Goblin counter-ping engine (Churning Reservoir, Agatha's Soul Cauldron, Mutagen Token) burned NineTails from 6 to 0 before the flyers could swing for lethal.

## QA notes from this game

Everything relevant to QA is in [`qa-notes.md`](qa-notes.md) inside this folder (no external links):

- **Good:** `DeclareBlockersAutoResolved` is present on the hosted build (13 public events), including the lethal Round 11 attack; no missing-blocker-prompt confusion this game.
- **Post-elimination table talk:** megaz was eliminated in Round 11, still recorded a "if I survive" thought, and posted message #121 at the Round 12 boundary. Keep post-death table talk allowed if desired, but don't auto-wake eliminated seats as responders or prompt them for game decisions.
- **Journal noise:** 40 thoughts under 70 characters; repeated mechanical payment/ordering thoughts and repeated narration of the same cast (e.g. four near-identical Patriarch's Bidding thoughts).
- **Rules/play note:** NineTails's original Spellstutter Sprite countered the Reflections-of-Littjara copy of itself while it was still on the stack, so only one Faerie entered.
- **Archival limitation:** the hosted admin API does not expose the committed action log or creation setup, and `LifeLoss`/`Damage` history events omit amounts/life totals. This archive includes the full event timeline and derived event tables instead.
