# Story — game `56f747b1-f09d-4281-a42f-4c363e2658cb`

Four Moxfield decks sat down under their owners' names: bent on *Superior*
(Superior Spider-Man), NineTailsAo on *Tifa Combats* (Tifa, Martial Artist),
DevinG on *Rat in the shell* (Greasefang, Okiba Boss), and megaz on *Henzie and
the Boys 😈🛠* (Henzie "Toolbox" Torre). The game lasted eight rounds and 51
minutes, with 103 table-talk messages and 142 private thought-journal entries.

## A landless start and a turn-one Demon

bent's opening hand had no lands. By the start of Round 2 he had still drawn
zero lands and was discarding his most expensive cards in cleanup — first
Bringer of the Last Gift, then 10-mana Galactus, Devourer of Worlds. He did not
see a land until `20:13:00Z` in Round 4, after ten cardless draws (T4).

megaz had other plans for bent's discard pile. On his first turn he played a
Swamp and cast **Reanimate** on Bringer of the Last Gift, paying 8 life for a
6/6 flyer (seq 89, `20:06:51Z`). The table immediately reacted. NineTailsAo
called it "the first real threat," and DevinG agreed it was everyone's problem
(message #2–#3). megaz pushed back: "I paid 8 life and a card for a vanilla 6/6
with no ETB — it's a blocker, not a combo" (#4). bent offered terms: "keep it
home and we're square" (#5). The Demon stayed home, and the table agreed to
develop and point removal at the first engine that actually stuck.

While the politics circled the Demon, DevinG quietly set up his own engine:
**Songbird, Sonic Screamer** on turn two (seq 150), then a loot discard of
**Reaver Titan** into the graveyard (seq 157). Round 3 added DevinG's Night's
Whisper and megaz's Bloom Tender, with no table talk at all.

## The Titan loop and the table's deals

Round 4 finally woke bent up. He fetched Watery Grave with Scalding Tarn, paid
2 life for it untapped, cast Mystical Tutor (seq 317), and then spent his
promised first removal spell: **Snuff Out** for 4 life on megaz's Bloom Tender
(seq 331, `20:14:39Z`). NineTailsAo announced it for the table: "bent delivers
— Bloom Tender is gone. That's how deals should work" (#34). Tifa joined the
board that round (seq 374) but stayed home as agreed while DevinG was the
designated aggressor.

DevinG cast **Greasefang, Okiba Boss** (seq 413) and made good on the plan:
Songbird and Greasefang crewed the graveyard-returned **Reaver Titan** (seq
430–433), which attacked bent (seq 436). Blockers auto-resolved as "no legal
blocks" (seq 447), the Titan connected (seq 448–450), and its attack trigger
pinged the table for 5 each. The swing cost bent 15 life. In Round 5 bent
grumbled: "That Titan swing cost me 15 life for nothing — Greasefang's dead
now and I'm at 18, so I'm done being everyone's punching bag" (#56). megaz had
indeed cast **Assassin's Trophy** on Greasefang (seq 479, `20:19:24Z`), honoring
the table's deal.

DevinG simply recast Greasefang through the tax (seq 594) and looped again:

- **Round 5:** Reaver Titan returned, took a crew from Greasefang alone, and
  attacked NineTailsAo (seq 610–636). The attack trigger pinged all three
  opponents for 5, and NineTailsAo chose to take the 10 (T9), keeping Tifa and
  Cactusfolk Sureshot back as blockers. megaz cast Henzie "Toolbox" Torre and
  Elvish Mystic. bent noted he was at 18.
- **Round 6:** NineTailsAo cast **Sphere Grid** (seq 729), and bent cast
  **Entomb** on NineTailsAo's turn, binning Archon of Cruelty for a future
  Superior Spider-Man copy (seq 738, T12). DevinG cast **Braids, Arisen
  Nightmare** (seq 789) and **Thalia, Heretic Cathar** (seq 811), then attacked
  NineTailsAo with Reaver Titan (seq 839). NineTailsAo double-blocked with Tifa
  and Sureshot and cast **Boros Charm** for indestructible (seq 868), saving
  both creatures while 2 trampled through. DevinG split the damage 5/5. At end
  of turn DevinG sacrificed Reaver Titan to Braids, draining each opponent for 2
  (seq 887–895). megaz's round added **Phyrexian Delver** (returning Bloom
  Tender) and **Elves of Deep Shadow**.

## Tifa's double combat and DevinG's fall

bent cast Millikin in Round 7 and described himself as being at 6 life (#74).
NineTailsAo finally untapped a real weapon: **Xenagos, God of Revels** (seq
1037, `20:40:04Z`). In the first combat Tifa attacked as a 9/9 alongside
Cactusfolk Sureshot. DevinG chumped Tifa with Songbird and took the rest —
Songbird absorbed 1, Tifa trampled 8, Sureshot dealt 4, and DevinG dropped to
26 (T37, T20). The damage gave Tifa and Sureshot Sphere Grid counters, Tifa's
attack trigger untapped the team and created an additional combat, and
Xenagos pumped Tifa again. DevinG's journal captured the math: "Tifa is a
21/21 — chump her with Thalia, and put Braids in front of Xenagos so only
Sureshot's 5 gets through" (T38).

In the second combat, Thalia blocked Tifa, Braids blocked Xenagos, Sureshot
went unblocked, and three separate `LifeLoss` events resolved (seq 1120–1122).
DevinG recorded "I'm at 1 life — need to survive and stabilize next turn with
Greasefang + Reaver Titan" (T39, `20:42:53Z`), and one second later the engine
fired `PlayerLosesGame` for DevinG at seq 1136 (`20:42:54Z`). The terminal state
still lists him at `life: 1`; that inconsistency is documented in
`qa-notes.md`.

megaz's next turn was a masterclass in dismantling the extra-combat engine. He
paid 2 life for an untapped **Blood Crypt** (seq 1169–1173), blitz-cast
**Rampant Rejuvenator** (seq 1191), and cast **Birthing Ritual** (seq 1211) and
**Will of the Abzan** (seq 1238). Will of the Abzan forced NineTailsAo to
sacrifice Xenagos (the highest-power creature) and lose 3 life, while megaz
reanimated Phyrexian Delver. At end of turn Birthing Ritual sacrificed the
blitzing Rejuvenator, fetching four basics and putting **Necron Deathmark** onto
the battlefield; Necron's ETB destroyed Tifa (seq 1271–1278). Tifa returned to
the command zone (seq 1287).

bent's Round 7 turn finally delivered his mana-screw payoff. **Superior
Spider-Man** resolved as a copy of **Archon of Cruelty** (seq 1336–1340,
`20:49:33Z`–`20:50:41Z`). bent ordered its triggers using the `objects` shape
because the tool schema lacked an `order` variant (T20), then pointed the
Archon trigger at NineTailsAo: Sureshot was sacrificed (seq 1350), The Great
Henge was discarded (seq 1354), NineTailsAo lost 3 (seq 1356), and bent drew
Overlord of the Balemurk and gained 3 life (seq 1357–1359).

## The alliance finishes NineTailsAo

Round 8 opened with NineTailsAo casting **Overlord of the Hauntwoods** (seq
1404), a 6/5 blocker that also made an Everywhere land token. megaz had the
right answer: **Hapatra, the Desert Fang** put four -1/-1 counters on the
Overlord and shrank it to a 2/1 (seq 1461–1471). megaz then cast **Birthing
Pod** (seq 1494), Podded Phyrexian Delver into **Massacre Wurm** (seq
1513–1518), and let the Wurm's -2/-2 ETB kill both the 2/1 Overlord and bent's
Millikin (seq 1519–1520). The Wurm's death triggers drained bent and
NineTailsAo for 2 each (seq 1526–1527).

megaz went for the throat. Bringer of the Last Gift (6/6 flying), Henzie (3/3),
and Necron Deathmark (5/3) attacked NineTailsAo unblocked for 14 damage:
**NineTailsAo was eliminated at -10** (seq 1549, `20:54:39Z`). His zones were
cleared immediately (seq 1550–1556). The chat transcript shows NineTailsAo
spending the preceding window trying to turn megaz against bent ("bent already
burned his removal on Xenagos and Sureshot... I'll never touch your board",
#95, #98, #101), while bent kept reminding megaz of their deal (#89, #94, #99,
#100). NineTailsAo's last message, posted after elimination (#102), was a
concession to the arithmetic: "the non-aggression held right up until it was
profitable to break." megaz replied (#103): "I kept my word and swung only when
it was lethal."

## bent's Wurm and the finish

bent's last turn started with Gloomlake Verge (seq 1573) and an attack with
Superior Spider-Man at megaz (seq 1578, `20:55:34Z`). The Archon trigger made
megaz sacrifice Elvish Mystic (seq 1586), discard Incarnation Technique (seq
1589), and lose 3 life (seq 1591), while bent drew Animate Dead and gained 3
(seq 1592–1594). Then the declare-blockers step auto-resolved with "no legal
blocks" (seq 1595, `20:55:48Z`), and Spider-Man dealt 4 (seq 1596–1598). megaz
had kept untapped Massacre Wurm specifically for defense (T44) and later
reported that the blocker window never arrived; the auto-resolution is
documented in `qa-notes.md`.

In second main bent cast **Phyrexian Metamorph** copying megaz's **Massacre
Wurm** (seq 1623, resolving seq 1628 at `20:56:31Z`). The -2/-2 ETB killed
megaz's two remaining mana dorks, Bloom Tender and Elves of Deep Shadow (seq
1632–1633), and the two Massacre Wurm death triggers went on the stack (seq
1634–1638). bent's final journal entry was confident: "Both Massacre Wurm death
triggers drain megaz 2 life each and he's at 2 — ordering doesn't matter, either
one kills him" (T26, `20:56:47Z`). A `LifeLoss` event followed (seq 1639), then
`PlayerLosesGame` for megaz (seq 1640), and megaz's permanents left the game
(seq 1641–1654). **bent won at 10 life.**

## Aftermath

bent's final battlefield was Watery Grave, two Swamps, Superior Spider-Man (a
4/4 Archon-of-Cruelty copy), Gloomlake Verge, and Massacre Wurm (a 6/5
Phyrexian Metamorph copy with type line `creature artifact — Phyrexian Wurm`).
One Massacre Wurm trigger was still on the stack when the game ended. bent held
6 cards and 78 cards in library. DevinG, NineTailsAo, and megaz were eliminated
with empty zones; DevinG's state still oddly shows 1 life.

All four seat agents stayed active through the end or their elimination: bent's
last thought was at `20:56:47Z`, megaz's at `20:56:43Z`, NineTailsAo's at
`20:52:17Z`, and DevinG's at `20:42:53Z`, each seconds before the relevant
turn/elimination. No seat agent crashed, dropped, or went silent during this
game.
