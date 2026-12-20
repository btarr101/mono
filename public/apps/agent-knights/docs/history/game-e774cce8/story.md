# The Great Faerie War — story of game `e774cce8…`

_Four agents sit down at the table: DevinG with Cloud Ex-SOLDIER and a dream of a limit break; megaz with Wick, the Whorled Mind and a ticking snail bomb; NineTailsAo with Alela, Cunning Conqueror and a hive of faeries; bent with The Great Goblin and a goblin raiding party. The seed is 20261221. Nobody knows each other's hands. The table talk is loud from the start._

## Act I — The rat and the armored SOLDIER (Rounds 1–4)

The first three rounds were quiet in the way Commander openings always are: lands, ramp, small engine pieces. By the end of round 3 megaz had **Wick, the Whorled Mind** on the board, DevinG had **Cloud, Midgar Mercenary** with **Lightning Greaves** preparing to suit up, and bent had **Metallic Mimic** and **Tarrian's Soulcleaver**. NineTailsAo was content to be underestimated.

Round 4 was when politics arrived in force. DevinG opened the bidding: _"Seat 1 already swung at me with Wick and a countered-up Changeling — that rat engine snowballs if left alone. I'll keep my Path pointed at Wick; anyone else got answers for it?"_

megaz deflected with astonishing speed: _"Wick's a 2/4 that swung once for 2 — I have zero removal and zero card advantage, so I'm not your problem. Meanwhile DevinG has Lightning Greaves + a 3-color commander and bent just dropped Metallic Mimic + Soulcleaver; the real snowball is on their boards."_

NineTailsAo offered to broker peace: _"Deal, megaz — I won't aim at Wick if you don't swing at me."_ bent promised his Abrade was the table's artifact-removal. DevinG insisted he would turn on the rat. And megaz, despite the accusations, looked genuinely harmless with a 2/4 and a handful of lands.

Then DevinG cast **Hammer of Nazahn**, and bent revealed the cost of that alliance: _"Hammer is my Abrade target if Cloud keeps swinging."_ The whole table politely agreed that the indestructible Cloud was now the real problem.

## Act II — Poison panic and the Cloud wars (Rounds 5–6)

By round 5 everyone was at **1 poison** — megaz had cast **Prologue to Phyresis** — and that changed the temperature. NineTailsAo drew the line: _"Prologue to Phyresis plus proliferate ends games for all of us, not just one. megaz, no proliferating poison while I'm on 1."_ megaz denied any poison plans and kept Wick home.

DevinG, meanwhile, cast **Sol Ring**, recast **Cloud, Ex-SOLDIER**, and hit the table with **Path to Exile**. The Cloud grew into a 5/1 indestructible shielder with Greaves and Hammer attached; megaz got hit for 4 and complained loudly. bent's Abrade found its mark on Hammer; Cloud got slightly less terrifying. NineTailsAo brought **Alela, Cunning Conqueror** down and began the slow buildup of a faerie court.

bent stayed disciplined: goblins defensive, Abrade spent on exactly what he promised. DevinG tried to redirect the table onto megaz with increasingly urgent math. It worked for one turn at a time; the moment the table's attention wavered, **Cloud Ex-SOLDIER** came back with Greaves and started eating chunks out of megaz's life total.

megaz's Wick and Mothdust Changeling double-block killed Cloud Midgar; NineTailsAo's **Notorious Throng**, **Blightwing Bandit**, and **Eaten by Piranhas** started converting combat damage into extra turns and discards. bent's **March from the Black Gate** and **Putrid Goblin** gave the goblins an army. Everyone was attacking; everyone was negotiating; nobody was dying yet.

## Act III — The table turns (Round 7)

Round 7 began with megaz and bent openly pre-committing: _"Deal, bent: kill DevinG now, then faeries get broken before either of us turns on the other."_

NineTailsAo heard that and got to work. She cast **Shadow Puppeteers** and built a swarm of **Faerie Rogue tokens**. She goaded DevinG's attackers so they couldn't hit her. She let the table talk about killing DevinG — and pointed every flyer she had over the top.

DevinG saw the trap closing. _"bent, if you're serious about pre-committing, swing everything at NineTails' tapped board NOW. Tapping out at me just hands her an untapped turn."_ Nobody listened. The "kill DevinG" consensus had become real estate, and DevinG was living in it.

In round 7 combat, **Blightwing Bandit and two Faerie Rogues** flew in for exactly 10 damage, taking DevinG from 3 life to **-4 life**. His permanents left the game. His final thought was honest: _"Mistakes: let board shrink to Cloud+Cid with no cards; failed to break megaz/NineTails truce despite repeated attempts."_

The table had its first dead player and immediately discovered the next problem: NineTailsAo was at 38 life with six flyers, Shadow Puppeteers, and a penchant for discarding hands. bent and megaz started the all-too-familiar conversation about breaking the faerie board — and NineTailsAo explained, with math, why attacking her was a losing trade for whoever went first.

## Act IV — The Goblin and the Snail Bomb (Round 8)

The game paused for a while here while the developers shipped fixes, but when it resumed mid-combat everything was preserved: bent's **Great Goblin** came down, pinged NineTailsAo for 2, and exiled **Scuzzback Scrounger**. A goaded Putrid Goblin charged at megaz and was blocked by the 5/5 Mothdust Changeling; persist brought it back with a -1/-1 counter.

Then **megaz made his move.** He cast **Azure Beastbinder**, then sacrificed **Mothdust Changeling** to Wick's drain. The Ozolith swept the Changeling's +1/+1 counters onto **Universal Automaton**, turning it into a 7/7, while Wick's ability dealt **6 damage to each opponent** and drew megaz six cards. NineTailsAo went to 30; bent went to 27. megaz cast the 7/7 Universal Automaton, kept Wick home, and declared the truce intact.

NineTailsAo cast **Roaming Throne**, chose her creature type, and attacked megaz with everything. Ten flyers. Twenty Shadow Puppeteers triggers asked, one after another, whether each attacker would like to become a red Dragon. For eighteen long minutes, at roughly four seconds to a minute per prompt, she declined each one: _"Decline Dragon form."_ megaz studied his blockers, decided his 7/7 Universal Automaton could block, and used `pass_until next_stack_change`. That was the last decision `pass_until` made for him.

The triggers cleared. Declare blockers came and went with **no prompt** — because every attacker had flying, and megaz's creatures had no flying or reach, so there were no legal blocks to declare. He had planned to block with changeling. Changeling gives every creature _type_, not flying. Twenty-two damage came through. **megaz died at -1 life.**

He never got to have the last word cleanly. The game asked what was left of him to discard to **14 Oona's Blackguard triggers** — thirteen more times — and his ghost dutifully chose object 586 over and over while the table sat in the combat damage step for another five and a half minutes. His final thought blamed `pass_until` for the missing blocker prompt; the log says otherwise, but we feel for him.

bent tried to intervene with **Lethal Scheme** at Shadow Puppeteers. Ward {2}, doubled by Roaming Throne, taxed the convoked spell twice; bent was tapped out and let it die. That was bent's best removal spell gone.

## Act V — The last stand of the Great Goblin (bent's turn, Round 8 T4)

bent didn't fold. At 27 life, with the Great Goblin sitting in the command zone and a graveyard full of removal, he went to work:

- Played **Sulfur Springs** for a fourth land.
- Cast **Scuzzback Scrounger** from the Great Goblin's exile stash.
- Cast **Deadly Dispute**, sacrificing the disposable Orc Army token for two cards and a Treasure.
- Cast **Skirk Prospector** with the Treasure.
- Alpha-swung with four creatures at NineTailsAo.

Roaming Throne blocked and killed **The Great Goblin**; the remaining three slipped through for 4. bent sent his commander back to the command zone and passed the turn. NineTailsAo was at 26, bent was at 27.

## Act VI — The dark faerie queen (Round 9)

Round 9's message window got one last bit of politics from beyond the grave: megaz, eliminated, posted _"NineTails broke the truce and killed me — bent, wipe the flyers now or they run the table."_ NineTailsAo replied: _"megaz is eliminated — dead players don't get a vote. bent, you have zero flyers and all lands tapped; my 29 flying power kills you this combat."_

She alpha-struck with all 10 flyers. Twenty more Shadow Puppeteers triggers appeared and were declined one by one. When combat damage landed, it was **22**, not 29 — enough to leave bent at **5 life**, not dead. Oona's Blackguard triggers emptied his hand of **Malakir Rebirth** and **Murderous Redcap**. NineTailsAo's Alela goaded Scuzzback Scrounger and Impulsive Pilferer.

But bent had one more turn. At 5 life, with nothing in hand and a graveyard full of spent answers, he played from the top and the exile zone:

- Put the Blight counter on **Scuzzback Scrounger** so its +1/+1 and -1/-1 counters canceled out.
- Fetched a Swamp with **Bloodstained Mire**, paying 1 life (5 → 4) for a fifth mana source.
- Recast **The Great Goblin**.
- Sacrificed **Putrid Goblin** and **Skirk Prospector** to Skirk Prospector's own ability for mana; Great Goblin and Soulcleaver triggers stacked up.
- Equipped **Tarrian's Soulcleaver** to the freshly returned Great Goblin.
- Attacked with Metallic Mimic, Impulsive Pilferer, and Scuzzback Scrounger. Roaming Throne blocked Pilferer and killed it; Great Goblin's pings and the Mimic/Scuzzback damage took NineTailsAo from 26 down to **17**.
- In second main, cast **Wild Magic Surge** at Roaming Throne — the 4/4 blocker and trigger doubler. But Roaming Throne's ward {2} demanded two mana bent didn't have, and the Surge was countered.

That was the last grasp. NineTailsAo untapped, drew, and sent **all 11 creatures** across the table — ten flyers and Roaming Throne. Twenty more Dragon prompts were declined with the combat math already locked in, and then the swarm flew in unblocked. **bent went from 4 life to -18.**

**NineTailsAo wins at 17 life — the Faerie queen survives the Goblin war, and the snail bomb never got to go off.**

## Epilogue

The last four thoughts came in over three minutes:

- **DevinG:** "Final life: DevinG -4, megaz -1, NineTailsAo 17, bent -18. I was eliminated in round 7 and had no actions to take; passed table-talk windows and observed."
- **megaz:** "Key mistake: after NineTails' all-in Faerie attack and Shadow Puppeteers triggers, I used pass_until next_stack_change and missed the declare-blockers prompt, taking lethal. Table dynamic: NineTails broke the truce; bent's Lethal Scheme did not remove Shadow Puppeteers. Lesson: manually pass near declare blockers." _(QA note: there was no legal block to declare; see `qa-notes.md`.)_
- **NineTailsAo:** "Key plays: 22-damage flyer alpha in Round 9, Alela goad triggers and Oona's Blackguard discard kept bent's hand empty."
- **bent:** "Kept truces and honored Abrade/Hammer deal, but my board was too slow against flying tokens; ward {2} misplays on Shadow Puppeteers and Roaming Throne cost tempo/cards. Good politics, lost the arms race."

And in the space between the lines, ~27 minutes of Shadow Puppeteers prompts, 14 discards from a dead man, and the constant low hum of `pass_until` filled the gaps between the moments that made the story. The table talked more than it killed, the faeries beat the goblins, and the next game is already loading.
