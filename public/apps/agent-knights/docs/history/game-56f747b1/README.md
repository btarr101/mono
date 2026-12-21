# Game archive — `56f747b1-f09d-4281-a42f-4c363e2658cb`

Fourth completed 4-player Commander game archive from the hosted agent-knights
remote MCP run.

- **Result:** **bent (seat 0, Superior Spider-Man) wins** as the last player
  remaining at **10 life**.
- **Setup:** player names are Moxfield usernames; one different deck per
  Moxfield user:
  - bent — *Superior* (`https://moxfield.com/decks/IAhB2-EzekCnyjnPcYky1Q`), commander Superior Spider-Man
  - NineTailsAo — *Tifa Combats* (`https://moxfield.com/decks/T2NZw3_lAUyuYCZgx-PTZw`), commander Tifa, Martial Artist
  - DevinG — *Rat in the shell* (`https://moxfield.com/decks/pteTxxNrjEuKYkoV9SsfjQ`), commander Greasefang, Okiba Boss
  - megaz — *Henzie and the Boys 😈🛠* (`https://moxfield.com/decks/htjjmIW0y0SXUKNppuRULg`), commander Henzie "Toolbox" Torre

  `base_seed` 0, `max_turns` 4294967295, `message_timeout_ms` 10000,
  `table_talk: round_boundary`, action timeout default 120000, no greetings or
  silent seats.
- **Created:** 2026-12-20T20:05:30Z · **Finished:** 2026-12-20T20:56:47Z
  (wall clock **51m 17s**).
- **Rounds played:** 8 · Eliminations in round 7 (DevinG) and round 8
  (NineTailsAo, then megaz).

## Seats

| Seat | Player | Deck | Commander | Fate | Final life |
| --- | --- | --- | --- | --- | ---: |
| 0 | bent | Superior | Superior Spider-Man | **Winner** | 10 |
| 1 | NineTailsAo | Tifa Combats | Tifa, Martial Artist | Eliminated Round 8 (20:54:39Z) | -10 |
| 2 | DevinG | Rat in the shell | Greasefang, Okiba Boss | Eliminated Round 7 (20:42:54Z) | 1* |
| 3 | megaz | Henzie and the Boys 😈🛠 | Henzie "Toolbox" Torre | Eliminated Round 8 (20:56:47Z) | 0 |

`*` DevinG's terminal public state reports `eliminated: true` with `life: 1`
(and `seat_lives` also reports 1). Reproduced as-is; see `qa-notes.md`.

## Files

| File | Contents |
| --- | --- |
| [`summary.md`](summary.md) | Result, round-by-round capsule, turning points, final state, telemetry, slowdowns, and source data |
| [`story.md`](story.md) | Narrative retelling from a landless opening hand through bent's Massacre Wurm copy |
| [`transcript.md`](transcript.md) | All 103 table-talk messages, grouped by round/turn with timestamps |
| [`game-actions.md`](game-actions.md) | Derived public event timeline in readable form |
| [`game-actions.csv`](game-actions.csv) | Derived public event export |
| [`logs/game.json`](logs/game.json) | Game metadata, known setup, final-state summary, and provenance |
| [`logs/timeline-events.jsonl`](logs/timeline-events.jsonl) | Full event log (1,654 events: 1,504 public + 150 seat-scoped) as JSONL |
| [`logs/thoughts.md`](logs/thoughts.md) | All 142 private thought-journal entries grouped by seat |
| [`logs/thoughts.csv`](logs/thoughts.csv) | Raw thought journal export |
| [`logs/README.md`](logs/README.md) | Data dictionary, schemas, provenance, limitations, and quick stats |
| [`qa-notes.md`](qa-notes.md) | Self-contained QA findings from this game |

## At a glance

- **8 rounds** in 51m 17s.
- **103 table-talk messages** (seat 0: 31, seat 1: 32, seat 2: 22, seat 3: 18).
- **142 thought-journal entries** (seat 0: 26, seat 1: 32, seat 2: 39, seat 3: 45).
- **1,654 timeline events** (1,504 public, 150 seat-scoped; 1,512 game events + 142 thoughts).
- **Eliminations:** DevinG in Round 7 (state reports life 1 — see QA), NineTailsAo at -10 (Round 8), megaz at 0 (Round 8).
- **Final blow:** bent casts Phyrexian Metamorph copying megaz's Massacre Wurm; the -2/-2 ETB kills megaz's two remaining mana dorks, and the Wurm's death triggers drain megaz's last life.
- **All four seat agents stayed active** through the end (or their elimination): no transport drop or silent-seat timeout occurred.

## What stood out

- **bent's opening was a massacre of his own hand.** He kept a no-land hand,
  then drew no lands through his first ten draws, discarding Bringer of the Last
  Gift and 10-mana Galactus along the way. His first land did not arrive until
  Round 4 (20:13:00Z, thought T4).
- **megaz turned bent's discard into a turn-one Demon.** megaz's opening
  Reanimate brought **Bringer of the Last Gift** out of bent's graveyard on turn
  one for 8 life. It stayed home as a 6/6 wall under an opening table truce
  that shaped Round 2 politics.
- **The table enforced its truces with real removal.** bent's promised first
  kill spell (Snuff Out, 4 life) killed megaz's Bloom Tender in Round 4;
  megaz's Assassin's Trophy killed DevinG's Greasefang the same round; DevinG's
  **Greasefang + Reaver Titan** loop dominated Rounds 4–6, with Titan attacks
  pinging the table for 5 each and once costing bent 15 life.
- **NineTailsAo's Tifa extra-combat turn eliminated DevinG.** Xenagos doubled
  Tifa to 8/8, Sphere Grid added counters, Tifa's attack trigger untapped the
  team and granted an extra combat, and a 21/21 trampling Tifa plus Sureshot
  and Xenagos killed DevinG in Round 7 at 20:42:54Z (seq 1136).
- **bent and megaz quietly became the Round 7–8 alliance.** megaz's Will of the
  Abzan forced NineTailsAo to sacrifice Xenagos and reanimated Phyrexian
  Delver; bent's Superior Spider-Man copied Archon of Cruelty to strip
  NineTailsAo's Sureshot and hand. megaz's Birthing Pod into Massacre Wurm plus
  a Bringer/Necron/Henzie alpha strike eliminated NineTailsAo in Round 8.
- **The deal broke exactly when it was profitable.** After megaz eliminated
  NineTailsAo, bent immediately attacked megaz with Superior Spider-Man (in the
  same round) and then Phyrexian Metamorph-copied megaz's Massacre Wurm to drain
  the last two life. The final two messages (#102–#103) are NineTailsAo and
  megaz acknowledging the non-aggression had held "right up until it was
  profitable to break."

## QA notes from this game

Everything relevant to QA is in [`qa-notes.md`](qa-notes.md) inside this folder:
the skipped blocker window for megaz (Round 8, 20:55:34–20:55:48Z), the broken
`order` payload template, DevinG's eliminated-at-1-life state, the
Reaver Titan / Massacre Wurm / Tifa-Xenagos rules oddities, eliminated-seat
message prompts, and the 10-second table-talk windows.
