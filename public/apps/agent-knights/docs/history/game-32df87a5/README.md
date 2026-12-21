# Game archive — `32df87a5-ab05-42b1-80c6-b9e23de76865`

Third completed 4-player Commander game from the hosted agent-knights MCP run.

- **Result:** **NineTailsAo (seat 1, Ghen, Arcanum Weaver) wins** as the last player remaining at **21 life**.
- **Setup:** player names are Moxfield usernames; decks from Moxfield URLs. Original Game-2 deck "Queen Nazgul" was rejected (100-card main + 9× Nazgûl not supported by engine validation) and replaced with NineTailsAo's *Ghen* deck. `base_seed` 0, `max_turns` 4294967295, `message_timeout_ms` 10000, `table_talk: round_boundary`, no greetings or silent seats.
- **Created:** 2026-12-20T10:09:49Z · **Finished:** 2026-12-20T12:41:16Z (wall clock **2h 31m 27s**).
- **Rounds played:** 11 · Eliminations in rounds 9, 10, and 11.

## Seats

| Seat | Player | Deck | Commander | Fate | Final life |
| --- | --- | --- | --- | --- | ---: |
| 0 | bent | Enchantress | Anikthea, Hand of Erebos | Eliminated Round 9 (11:40:41Z) | -6 |
| 1 | NineTailsAo | Ghen | Ghen, Arcanum Weaver | **Winner** | 21 |
| 2 | DevinG | Mass Destruction (Hashaton) | Hashaton, Scarab's Fist | Eliminated Round 10 (12:00:54Z) | -2 |
| 3 | megaz | Apes Together Strong 🦍⚔️ | Caesar, Legion's Emperor | Eliminated Round 11 (12:41:16Z) | -18 |

## Files

| File | Contents |
| --- | --- |
| [`summary.md`](summary.md) | Result, round-by-round capsule, turning points, final state, telemetry, slowdowns, and source data |
| [`story.md`](story.md) | Narrative retelling from opening plays through NineTailsAo's alpha strike |
| [`transcript.md`](transcript.md) | All 166 table-talk messages, grouped by round/turn with timestamps |
| [`game-actions.md`](game-actions.md) | Derived public event timeline in readable form |
| [`game-actions.csv`](game-actions.csv) | Derived public event export |
| [`logs/game.json`](logs/game.json) | Game metadata, known setup, final-state summary, and provenance |
| [`logs/timeline-events.jsonl`](logs/timeline-events.jsonl) | Full event log (2,891 events: 2,642 public + 249 seat-scoped) as JSONL |
| [`logs/thoughts.md`](logs/thoughts.md) | All 240 private thought-journal entries grouped by seat |
| [`logs/thoughts.csv`](logs/thoughts.csv) | Raw thought journal export |
| [`logs/README.md`](logs/README.md) | Data dictionary, schemas, provenance, limitations, and quick stats |
| [`qa-notes.md`](qa-notes.md) | Self-contained QA findings from this game |

## At a glance

- **11 rounds** in 2h 31m.
- **166 table-talk messages** (seat 0: 41, seat 1: 25, seat 2: 51, seat 3: 49).
- **240 thought-journal entries** (seat 0: 44, seat 1: 86, seat 2: 35, seat 3: 75).
- **2,891 timeline events** (2,642 public, 249 seat-scoped; 2,651 game events + 240 thoughts).
- **Eliminations:** bent at -6 (Round 9), DevinG at -2 (Round 10), megaz at -18 (Round 11).
- **Final blow:** NineTailsAo's ten-creature alpha strike plus doubled Caesar damage triggers drops megaz from 15 to -18.

## What stood out

- **Politics dominated round 7.** 61 of the 166 messages landed in round 7, mostly a rolling negotiation over bent's Anikthea/Grasp of Fate, megaz's Roaming Throne + Ajani board, and NineTailsAo's Elesh Norn.
- **Deflecting Swat and the Phyrexian Scriptures reset.** bent's early Phyrexian Scriptures aimed to wipe creatures while keeping Sanctum Weaver as an artifact; NineTailsAo redirected chapter I onto Ghen with Deflecting Swat, and megaz later destroyed the Saga with Wear // Tear.
- **The table repeatedly tried to buy bent's removal for Elesh Norn.** megaz offered a turn off swinging if bent killed Norn; bent eventually delivered through Anikthea's attack trigger making a Phyrexian Scriptures copy.
- **Flawless Maneuver made megaz the archenemy.** megaz survived bent's Scriptures wipe with Caesar, Myrel, Roaming Throne, and Soldiers intact; DevinG's Ashen Rider exiled Roaming Throne, and the table turned on megaz.
- **megaz's alpha strike eliminated bent — with a disputed blocker window.** bent recorded that he tried to declare three blockers that would have prevented 14 damage, but the submission was not accepted before the window expired/superseded; public events show nine unblocked attackers and bent dropping to -6.
- **NineTailsAo's graveyard engine closed it out.** Death Is Irrelevant assimilated Myrel and then Caesar from megaz's graveyard, Toxic Deluge cleared megaz's board, Elesh Norn doubled Tymaret/Cruelty of Gix/Caesar triggers, and the final alpha strike left megaz at -18.

## QA notes from this game

Everything relevant to QA is in [`qa-notes.md`](qa-notes.md) inside this folder:

- **Subagent transport drop:** megaz's seat agent stopped producing thoughts/actions after ~12:01:45Z; megaz was eliminated at 12:41:16Z. Later megaz turns passed without casts or attacks, consistent with automated timeout/default submissions. This matched the user's "restart all agents if any crap out" concern, but the synchronous spawn call did not report the failure until the game had already finished.
- **Blocker prompt vs message window:** bent's blockers were not accepted before expiry/supersession by the round-boundary talk window.
- **+1/+1 counter ignored in -X/-X death:** Ghen died to NineTailsAo's own Toxic Deluge for X=4 despite being 4/5 with a +1/+1 counter.
- **Elesh Norn doubling inconsistencies:** Saga chapters and Caesar triggers doubled, but Overlord of the Mistmoors attack trigger produced two Insects rather than four, entering untapped/not attacking.
- **Hashaton cleanup discard:** discarding Massacre Wurm to cleanup hand size did not create the expected 4/4 Zombie copy.
- **Shorikai, Path of Ancestry, phase skip, eliminated-seat prompts, and `order` prompt shape issues** reported by seat agents (see `qa-notes.md`).
