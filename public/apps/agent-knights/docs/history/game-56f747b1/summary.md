# Summary — game `56f747b1-f09d-4281-a42f-4c363e2658cb`

## Result

**bent (seat 0, Superior Spider-Man) wins**, last player remaining at **10 life**.

| Seat | Player      | Deck                    | Commander              | Fate          | Eliminated at                   | Final life |
| ---: | ----------- | ----------------------- | ---------------------- | ------------- | ------------------------------- | ---------: |
|    0 | bent        | Superior                | Superior Spider-Man    | **Winner**    | —                               |         10 |
|    1 | NineTailsAo | Tifa Combats            | Tifa, Martial Artist   | Eliminated R8 | 2026-12-20T20:54:39Z (seq 1549) |        -10 |
|    2 | DevinG      | Rat in the shell        | Greasefang, Okiba Boss | Eliminated R7 | 2026-12-20T20:42:54Z (seq 1136) |         1* |
|    3 | megaz       | Henzie and the Boys 😈🛠 | Henzie "Toolbox" Torre | Eliminated R8 | 2026-12-20T20:56:47Z (seq 1640) |          0 |

`*` Terminal public state and `seat_lives` both report DevinG at `life: 1`
with `eliminated: true`; see `qa-notes.md`.

- Created `2026-12-20T20:05:30Z`, finished `2026-12-20T20:56:47Z` (**51m 17s**).
- 8 rounds.
- Setup: player names = Moxfield usernames; one different deck per Moxfield
  user (`IAhB2-EzekCnyjnPcYky1Q`, `T2NZw3_lAUyuYCZgx-PTZw`,
  `pteTxxNrjEuKYkoV9SsfjQ`, `htjjmIW0y0SXUKNppuRULg`); `base_seed` 0;
  `max_turns` 4294967295; `message_timeout_ms` 10000;
  `table_talk: round_boundary`; action timeout default 120000; no greetings,
  no silent seats.

## Round-by-round capsule

| Round | What happened                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ----: | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
|     1 | Opening development turns — and a disaster for bent, who has no lands. megaz plays Reanimate on bent's discarded **Bringer of the Last Gift** for 8 life (seq 89, 20:06:51Z), starting the game with a 6/6 flyer.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
|     2 | DevinG casts **Songbird, Sonic Screamer** and loots **Reaver Titan** into the graveyard (seq 150–157). Table talk opens with a truce over megaz's Demon: megaz keeps it home; bent promises removal at the first real engine; the table accepts. bent reveals he has drawn zero lands and is discarding bombs (Bringer, Galactus). 22 messages.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
|     3 | DevinG casts **Night's Whisper** (seq 239); megaz casts **Bloom Tender** (seq 274). bent still has no lands. No table-talk messages this round.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
|     4 | bent finally draws a land at 20:13:00Z (T4): **Scalding Tarn** → **Watery Grave** (paying 2) → **Mystical Tutor** (seq 317) → **Snuff Out** for 4 life kills megaz's **Bloom Tender** (seq 331) as promised. NineTailsAo casts **Tifa, Martial Artist** (seq 374). DevinG casts **Greasefang** (seq 413) and immediately has her crew the hasted **Reaver Titan**, which attacks bent (seq 436–450); blockers auto-resolve as "no legal blocks" and the Titan plus its 5-damage trigger cost bent 15 life (message #56). megaz casts **Assassin's Trophy** on Greasefang (seq 479). 33 messages.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
|     5 | NineTailsAo casts **Cactusfolk Sureshot** (seq 541). DevinG recasts Greasefang through tax (seq 594), returns Reaver Titan and attacks NineTailsAo (seq 610–636); the attack trigger pings all three opponents for 5 and the Titan connects for 10, which NineTailsAo chooses to take (T9). megaz casts **Henzie "Toolbox" Torre** (seq 671) and **Elvish Mystic** (seq 683). bent notes he is at 18 after the Titan swing (message #56). 5 messages.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
|     6 | NineTailsAo casts **Sphere Grid** (seq 729). bent casts **Entomb** during NineTailsAo's turn, binning **Archon of Cruelty** (seq 738, T12). DevinG casts **Braids, Arisen Nightmare** (seq 789) and **Thalia, Heretic Cathar** (seq 811), then attacks NineTailsAo with Reaver Titan (seq 839). NineTailsAo double-blocks with Tifa and Sureshot and casts **Boros Charm** for indestructible (seq 868) so both survive; DevinG splits 5/5. DevinG sacrifices Reaver Titan to Braids at end of turn, draining each opponent 2 (seq 887–895). megaz casts **Phyrexian Delver** (blitz, returning Bloom Tender) and **Elves of Deep Shadow** (seq 929–947). 13 messages.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
|     7 | bent casts **Millikin** (seq 988) and sits at 6 life. NineTailsAo casts **Xenagos, God of Revels** (seq 1037) and attacks DevinG in two combats: the first with a 9/9 Tifa and Sureshot (Songbird chumps Tifa, DevinG takes 12), then an extra combat with a **21/21 Tifa**, Sureshot, and Xenagos. Thalia blocks Tifa, Braids blocks Xenagos, Sureshot goes unblocked, and three LifeLoss events resolve (seq 1120–1122). DevinG records being at 1 life (T39); **PlayerLosesGame** fires at 20:42:54Z (seq 1136) — **DevinG eliminated** (state shows life 1; see QA). megaz then pays 2 life for **Blood Crypt** (seq 1169–1173), blitzes **Rampant Rejuvenator** (seq 1191), casts **Birthing Ritual** (seq 1211) and **Will of the Abzan** (seq 1238): NineTailsAo sacrifices Xenagos (highest power) and loses 3, while megaz reanimates Phyrexian Delver. At end step Birthing Ritual sacrifices Rejuvenator, fetches **Necron Deathmark** and four basics, and Necron's ETB destroys Tifa (seq 1271–1278); Tifa returns to the command zone (seq 1287). bent casts **Superior Spider-Man** (seq 1336); it resolves copying **Archon of Cruelty** (20:50:41Z). After ordering triggers with the `objects` shape (T20), bent targets NineTailsAo: Sureshot is sacrificed (seq 1350), The Great Henge is discarded (seq 1354), NineTailsAo loses 3 (seq 1356), and bent draws a card and gains 3 (seq 1357–1359). 15 messages.                                                 |
|     8 | NineTailsAo casts **Overlord of the Hauntwoods** (seq 1404), creating an Everywhere land token. megaz casts **Hapatra, the Desert Fang** (seq 1461) and puts four -1/-1 counters on the Overlord (making it a 2/1), casts **Birthing Pod** (seq 1494), and Pods Phyrexian Delver into **Massacre Wurm** (seq 1513–1518). The Wurm's -2/-2 kills bent's Millikin and NineTailsAo's Overlord; its death triggers drain bent 2 and NineTailsAo 2 (seq 1526–1527). megaz alpha-strikes NineTailsAo with Bringer of the Last Gift, Henzie, and Necron Deathmark for 14: **NineTailsAo eliminated at -10** (seq 1549, 20:54:39Z). On bent's turn, Gloomlake Verge comes down (seq 1573), and Superior Spider-Man attacks megaz (seq 1578). The Archon trigger makes megaz sacrifice Elvish Mystic, discard Incarnation Technique, and lose 3, while bent draws Animate Dead and gains 3 (seq 1586–1594). Blockers auto-resolve as "no legal blocks" (seq 1595) and Spider-Man deals 4 (seq 1596–1598) — megaz reports the blocker window was skipped despite keeping untapped Massacre Wurm. In second main bent casts **Phyrexian Metamorph** copying megaz's **Massacre Wurm** (seq 1623, resolving 1628). The -2/-2 kills megaz's Bloom Tender and Elves of Deep Shadow (seq 1632–1633, 20:56:43Z); the two Wurm death triggers go on the stack (seq 1634–1638), megaz loses life (seq 1639) and **loses the game at 0** (seq 1640, 20:56:47Z). **bent wins at 10 life.** 15 messages. |

## Turning points

1. **bent's ten-draw land drought and megaz's turn-one Bringer (Round 1).**
   bent kept a no-land hand and drew no lands through ten draws, discarding
   Bringer of the Last Gift and Galactus. megaz Reanimated Bringer on his first
   turn for 8 life; the opening truce that kept the 6/6 home defined the early
   political table.
2. **The Greasefang + Reaver Titan loop and the table's removal deals
   (Rounds 4–6).** bent's Snuff Out killed megaz's Bloom Tender as promised;
   megaz's Assassin's Trophy killed Greasefang; DevinG recast Greasefang and
   rode Reaver Titan's 10/10 trample plus 5-to-each attack trigger while
   NineTailsAo double-blocked with Tifa + Sureshot and saved both with Boros
   Charm.
3. **NineTailsAo's Tifa/Xenagos extra-combat turn (Round 7).** Xenagos pumped
   Tifa, Sphere Grid added counters, Tifa untapped the team and granted an
   extra combat, and the 21/21 Tifa + Sureshot + Xenagos swing eliminated
   DevinG at 20:42:54Z (seq 1136).
4. **megaz's Will of the Abzan and Necron Deathmark (Round 7).** On the turn
   after DevinG died, megaz forced NineTailsAo to sacrifice Xenagos, reanimated
   Phyrexian Delver, and used Birthing Ritual → Necron Deathmark to destroy
   Tifa, defusing the extra-combat engine.
5. **bent's Superior Spider-Man copies Archon of Cruelty (Round 7).** Bent's
   commander stripped NineTailsAo's Cactusfolk Sureshot, forced a discard, and
   drained 3 while gaining 3, pulling bent back into the game after his mana
   screw.
6. **megaz's Pod into Massacre Wurm and alpha strike (Round 8).** Hapatra
   shrank Overlord of the Hauntwoods, Birthing Pod fetched Massacre Wurm to
   clear the board, and Bringer + Henzie + Necron dealt 14 to eliminate
   NineTailsAo.
7. **bent's Phyrexian Metamorph copying Massacre Wurm (Round 8).** The -2/-2
   ETB killed megaz's last two mana dorks; the Wurm death triggers drained
   megaz's final life. The same turn's Spider-Man attack also saw the
   auto-resolved blocker window reported as a bug by megaz.

## Final state notes

- **bent:** 10 life; hand 6, library 78; six battlefield permanents: Watery
  Grave, two Swamps, Superior Spider-Man (4/4, commander, type line
  `creature — Archon Spider Human Hero`, tapped), Gloomlake Verge, and
  Massacre Wurm (6/5, untapped, type line `creature artifact — Phyrexian
Wurm` — a Phyrexian Metamorph copy). The stack still holds one Massacre Wurm
  trigger (`Whenever a creature an opponent controls dies, that player loses
2 life.`) at the moment the game ends.
- **NineTailsAo:** -10 life; eliminated; zones empty.
- **DevinG:** 1 life; eliminated; zones empty (state anomaly; see QA).
- **megaz:** 0 life; eliminated; zones empty.
- **Closing thoughts:**
    - _bent (T26, 20:56:47Z):_ "Both Massacre Wurm death triggers drain megaz 2
      life each and he's at 2 — ordering doesn't matter, either one kills him."
    - _NineTailsAo (T32, 20:52:17Z):_ "Cast normally for 3GG — I need a real 6/5
      blocker for bent's Superior Spider-Man next turn, and the Everywhere land
      token still ramps me to six mana for Tifa."
    - _DevinG (T39, 20:42:53Z):_ "Both creatures died; order irrelevant. I'm at 1
      life — need to survive and stabilize next turn with Greasefang + Reaver
      Titan."
    - _megaz (T45, 20:56:43Z):_ "Order the two dead mana dorks into my graveyard
      (order is irrelevant for me right now)."

## Telemetry

| Metric                               | Value                                                                |
| ------------------------------------ | -------------------------------------------------------------------- |
| Timeline events                      | 1,654 (1,504 public, 150 seat-scoped)                                |
| Game events                          | 1,512 (1,504 public + 8 hidden draws)                                |
| Thought-journal entries              | 142 (seat 0: 26, seat 1: 32, seat 2: 39, seat 3: 45)                 |
| Table-talk messages                  | 103 (seat 0: 31, seat 1: 32, seat 2: 22, seat 3: 18)                 |
| Rounds / wall time                   | 8 rounds / 51m 17s                                                   |
| Eliminations                         | R7 DevinG (seq 1136), R8 NineTailsAo (seq 1549), R8 megaz (seq 1640) |
| `DeclareBlockersAutoResolved` events | 3 (seq 447, 1531, 1595)                                              |
| Spell casts / resolutions            | 30 / 30                                                              |
| Last event                           | 2026-12-20T20:56:47Z (seq 1654)                                      |

**Committed action log:** not available from the hosted remote API with the
admin token — `get_game_actions` and `/api/games/{id}/actions` expose only the
current pending view. `game-actions.md`/`.csv` are therefore a derived
public-event timeline; see `logs/README.md`.

### Slowdowns / long gaps observed

| Event                                                                | Time span                              |   Cost |
| -------------------------------------------------------------------- | -------------------------------------- | -----: |
| Round 6: NineTailsAo Cactusfolk Sureshot trigger → next public event | 20:30:39 → 20:32:11Z (seq 751 → 752)   | 1m 32s |
| Round 7: megaz precombat main phase → next event                     | 20:43:04 → 20:44:34Z (seq 1166 → 1167) | 1m 30s |
| Round 5: DevinG Greasefang cast → Reaver Titan zone change           | 20:23:08 → 20:24:24Z (seq 609 → 610)   | 1m 16s |
| Round 7: megaz Blood Crypt choice → next event                       | 20:44:34 → 20:45:48Z (seq 1167 → 1168) | 1m 14s |
| Round 7: bent Superior Spider-Man cast → resolve                     | 20:49:33 → 20:50:41Z (seq 1337 → 1338) | 1m 09s |

No multi-minute break: the longest gap was 1m 32s, and the game completed in
51 minutes. The 10-second table-talk message timeout kept the round-boundary
talk windows tight.

## Source data

Exported from the hosted remote MCP/HTTP server at
`https://agentknights.btarr.xyz` on 2026-12-20 using the game's admin token.
Files: `/api/games/{id}`, `/state`, `/messages`, and `/history` (full state +
1,654 events). The admin token is not stored in this archive. See
`logs/README.md` for schemas, provenance, and known limitations.
