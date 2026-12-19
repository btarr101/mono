# Commander Game Rundown

**Simulation ID:** `sim_69b0ea0b-469b-4fde-b28d-69ad4fdb50aa`
**Game ID:** `sim_69b0ea0b-469b-4fde-b28d-69ad4fdb50aa:0`
**Seed:** `6238072747940578789`
**Result:** Alice wins on turn 17

## Setup

| | Alice (seat 0) | Bob (seat 1) |
|---|---|---|
| Commander | Grunn, the Lonely King | Isamaru, Hound of Konda |
| Deck | 99 Forests | 99 Plains |
| Opening hand | 7 Forests | 7 Plains |

Both hands were kept automatically (mulligans aren't modeled yet).

## Turn by turn

| Turn | Player | What happened |
|---|---|---|
| 1 | Alice | Draws Forest, plays Forest. No spell. |
| 2 | Bob | Draws Plains, plays Plains, taps it to cast **Isamaru, Hound of Konda** ({W}, 2/2). |
| 3 | Alice | Land drop, nothing else. |
| 4 | Bob | Land drop. Isamaru attacks unblocked → **Alice 40 → 38**. |
| 5 | Alice | Land drop. |
| 6 | Bob | Land drop. Isamaru attacks unblocked → **Alice 38 → 36**. |
| 7 | Alice | Land drop. |
| 8 | Bob | Land drop. Isamaru attacks unblocked → **Alice 36 → 34**. |
| 9 | Alice | Land drop. |
| 10 | Bob | Land drop. Isamaru attacks unblocked → **Alice 34 → 32**. |
| 11 | Alice | Land drop (6 lands). Taps all six and casts **Grunn, the Lonely King** (5/5, 6 mana; not kicked). Grunn is untapped and ready, but Isamaru is untapped too, so Alice doesn't swing. |
| 12 | Bob | Land drop. Bob attacks with Isamaru; Alice **blocks with Grunn**. Grunn takes 2, Isamaru takes 5 → **Isamaru is destroyed** and goes to the command zone. Bob never recasts it. |
| 13 | Alice | Land drop. Grunn **attacks alone** → its attack trigger doubles it to **10/10**, unblocked → **Bob 40 → 30** (10 commander damage). |
| 14 | Bob | Land drop. No board presence. |
| 15 | Alice | Land drop. Grunn attacks alone → doubled to 10/10, unblocked → **Bob 30 → 20** (20 commander damage). |
| 16 | Bob | Land drop. Still nothing to block with. |
| 17 | Alice | Land drop. Grunn attacks alone → doubled to 10/10, unblocked → **Bob 20 → 10**, which pushes Grunn to **30 commander damage** (≥ 21). **Bob loses the game.** |

## Final state

- **Winner:** Alice on turn 17
- **Alice:** 32 life (took 8 from four unblocked Isamaru attacks), Grunn on the battlefield
- **Bob:** 10 life, but eliminated by commander damage — 3 unblocked doubled Grunn attacks (10 each) = 30 commander damage, crossing the 21 threshold
- **Key decision:** Turn 12, Bob attacked Isamaru into a 5/5 Grunn. Alice blocked and traded up, removing Bob's only creature and clearing the way for Grunn to attack alone every turn (which is exactly what powers Grunn's "attacks alone" double trigger). After that, the game was effectively over.

Notably, Grunn was cast unkicked at 6 mana; had Alice waited to kick it for 9, it would have entered with five +1/+1 counters, but the unkicked 10/10 swings were already enough.
