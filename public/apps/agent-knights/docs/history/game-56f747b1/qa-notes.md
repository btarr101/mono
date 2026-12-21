# QA notes — game `56f747b1-f09d-4281-a42f-4c363e2658cb`

This file is self-contained: all findings below are supported by the data in
this folder (`transcript.md`, `game-actions.md`/`.csv`, `logs/timeline-events.jsonl`,
`logs/thoughts.md`, `logs/game.json`), unless explicitly marked as
agent-reported from live action prompts that are not present in the exported
history.

## 1. Critical gameplay issue: megaz's blocker window skipped after Superior Spider-Man's attack trigger

**What happened**

- Round 8, turn 3, `2026-12-20T20:55:34Z`: bent attacked megaz with Superior
  Spider-Man. Public events show `CreatureAttacked: Superior Spider-Man`
  (seq 1578) and `PlayerAttackDeclaration` (seq 1579), followed by the
  Archon-of-Cruelty copy trigger at seq 1581–1584.
- At `20:55:45Z` the trigger resolved: megaz sacrificed Elvish Mystic (seq
  1586), discarded Incarnation Technique (seq 1589), and lost 3 life (seq
  1591); bent drew Animate Dead (seq 1592) and gained 3 life (seq 1594).
- Three seconds later, at `20:55:48Z`, the log shows
  `DeclareBlockersAutoResolved` with summary "no legal blocks; resolved
  automatically" (seq 1595), then `CreatureAttackedAndUnblocked: Superior
  Spider-Man` (seq 1596), `Damage: Superior Spider-Man` (seq 1597), and
  `LifeLoss` (seq 1598), followed immediately by
  `BeginningOfPostcombatMainPhase` (seq 1600).
- megaz's last thought before combat (T44, `20:55:45Z`) says he sacrificed
  Elvish Mystic and kept "the 6/6 Bringer, Wurm, Hapatra, and Necron for
  defense and the crackback." He had an untapped Massacre Wurm (6/5) available
  and later reported that after answering the "Sacrifice exactly 1 creature"
  prompt, `get_game_actions` returned `waiting` and then the game jumped
  straight to second main; Spider-Man hit him for 4. megaz says this cost him
  the game.

**Assessment**

- The active combat decision should outrank optional table-talk prompts.
- The engine should not auto-resolve blockers as "no legal blocks" when a legal
  block exists. Verify whether the post-sacrifice prompt transition cleared the
  blocker seat's pending view or the engine's `can_block` calculation.
- At minimum, surface a rejected/expired blocker submission and allow a
  resubmit before applying damage.

## 2. Critical rules/state issue: DevinG eliminated while at 1 life

**What happened**

- Round 7, turn 2, `2026-12-20T20:42:51Z`: after NineTailsAo's second combat
  (Tifa, Sureshot, Xenagos), three `LifeLoss` events resolved (seq 1120–1122).
- DevinG's T39 (`20:42:53Z`) says: *"Both creatures died; order irrelevant. I'm
  at 1 life — need to survive and stabilize next turn with Greasefang + Reaver
  Titan."*
- One second later, `PlayerLosesGame` for DevinG fired at seq 1136
  (`20:42:54Z`), followed by zone cleanup (seq 1124–1135).
- Terminal public state still reports DevinG as `eliminated: true` with
  `life: 1`, and the metadata `seat_lives` array also reports seat 2 at `1`.
- A seat-reported transient snapshot showed the same combination (`eliminated:
  true` with 1 life) before engine removal.

**Assessment**

- A player should only lose for having 0 or less life (or another rules
  condition), and terminal state should not show an eliminated player with
  positive life. Check the order of life-loss application, state-based-action
  checks, and elimination cleanup, and check whether the combat damage/life
  update was applied to a stale player view.
- Related final-life anomaly: megaz was at 2 life before bent's two Massacre
  Wurm drains (bent T24/T26); the terminal state records megaz at `0`. The
  public history shows two triggers placed on the stack (seq 1637–1638) but
  only one `LifeLoss` event (seq 1639) before `PlayerLosesGame` (seq 1640),
  which is consistent with losing during the first drain but does not show the
  second trigger resolving. Confirm whether state-based loss at 0 is intended
  to interrupt the remaining trigger and whether the single aggregated
  `LifeLoss` event is expected.

## 3. Rules/engine anomalies

### 3.1 Reaver Titan "Gatling Blaster" ability text and targeting

- Agent-reported: Reaver Titan's "Gatling Blaster" ability text was garbled,
  and its attack trigger resolved as 5 damage to each opponent rather than one
  target.
- Public history confirms the trigger hit all three opponents on each attack:
  Round 4 T3 seq 441–446 (LifeLoss/Damage to seats 3, 0, and 1), Round 5 T3
  seq 627–632, and Round 6 T3 seq 844–849.
- The exported history does not include card ability text. Verify whether the
  displayed text is garbled and whether 5-damage-to-each-opponent matches the
  intended Reaver Titan card text; if it does, fix the display; if not, fix the
  effect/targeting.

### 3.2 Xenagos / Tifa power and extra-combat math

- NineTailsAo's journal has shifting numbers across the two Round 7 combats:
  T17–T18 (`20:40:54Z`–`20:40:58Z`) expected Tifa to become an 8/8 trampler
  for the first combat; T22–T23 (`20:42:12Z`–`20:42:15Z`) pumped Tifa "10/10 →
  20/20"; T24 (`20:42:28Z`) called her 20/20.
- DevinG observed Tifa as a 9/9 first combat (T37, `20:41:32Z`) and a 21/21
  second combat (T38, `20:42:42Z`). Seat reports mention the buff reading
  +16/+16 with Tifa 21/21 carrying a single +1/+1 counter.
- Public events: Sphere Grid `MarkersChanged` on Tifa and Cactusfolk Sureshot
  at the end of the first combat (seq 1083–1084); the second combat runs seq
  1086–1152 with `MarkersChanged` on Tifa, Sureshot, and Xenagos at seq
  1149–1151.
- Flag for a rules check on Tifa's extra-combat trigger stacking with Xenagos's
  doubling and Sphere Grid's +1/+1 counters.

### 3.3 Sphere Grid + Tifa produced repeated mid-combat phase/untap events

- After the first combat in Round 7 T2, the log shows `PermanentUntapped` for
  Tifa, Cactusfolk Sureshot, and Xenagos (seq 1080–1082), `EndOfCombat` (seq
  1085), and immediately `BeginningOfCombat` (seq 1086) for the additional
  combat.
- After the second combat, `PermanentUntapped` again hits all three (seq
  1146–1148), followed by Sphere Grid `MarkersChanged` (seq 1149–1151) and
  `EndOfCombat` (seq 1152).
- Verify that the extra-combat phase transition and untap timing match Tifa's
  oracle text and that creatures are not untapped while still attacking when
  they should not be.

### 3.4 Massacre Wurm death triggers and copy type line

- Round 8 T3: bent's Phyrexian Metamorph copied megaz's Massacre Wurm and
  resolved at seq 1628 (`20:56:31Z`). Its -2/-2 ETB killed megaz's Bloom Tender
  and Elves of Deep Shadow (seq 1632–1633, `20:56:43Z`). Two
  `AbilityTriggered: Massacre Wurm` events fired (seq 1634–1635) and two
  `StackObjectAdded` events followed (seq 1637–1638). Public history then shows
  a single `LifeLoss` (seq 1639) and `PlayerLosesGame` (seq 1640).
- The final state's stack still contains one Massacre Wurm trigger:
  *"Whenever a creature an opponent controls dies, that player loses 2 life."*
- The final state's Massacre Wurm has type line
  `creature artifact — Phyrexian Wurm` because Phyrexian Metamorph is an
  artifact. This is likely expected for a copy effect, but confirm the type
  line is intended.
- Verify that each dying creature produces its own drain event and explain or
  fix the single aggregated `LifeLoss` event.

### 3.5 Fell the Profane // Fell Mire back face not offered as a playable land

- bent T9 (`20:14:36Z`, seq 319) recorded that Fell the Profane // Fell Mire is
  a modal DFC and that its back face is a land that "guarantees my land drop
  next turn." bent and NineTailsAo reference the card in messages #79 and #84
  (`20:45:28Z`, `20:46:32Z`).
- Public events contain no land play or cast of Fell the Profane or Fell Mire.
- Verify that modal DFC land faces are offered as playable land drops and can be
  put onto the battlefield face-up as the land side.

### 3.6 Trigger-order sentinel IDs (agent-reported, not in history)

- A seat reported that trigger-order prompts sometimes used sentinel object ids
  such as `9007199254740991` instead of real object ids.
- A search of this archive's exported history for `9007199254740991` and
  `9007199` returns no hits; this was observed only in live action prompts.

## 4. API / UX issues

### 4.1 `order` prompt payload is broken as advertised

- bent T20 (`20:51:39Z`, seq 1344) wrote: *"The tool schema lacks an order
  variant, so I'm submitting the two trigger ids via the objects shape in
  order; either trigger order resolves identically."*
- Seat reports say the `submission_template` advertised
  `{"kind":"order","object_ids":[...]}` but deserialization failed because
  `GameActionPayloadRequest` has no `order` variant; submitting
  `{"kind":"objects","object_ids":[...]}` worked instead. This was hit by
  bent, DevinG, and megaz in this game and also in game `32df87a5`.
- Ordering prompts appear throughout the thoughts: DevinG T34 (seq 882),
  NineTailsAo T17 (seq 1045), megaz T26 (seq 1256), NineTailsAo T28 (seq
  1279), bent T20 (seq 1344), megaz T41 (seq 1523), megaz T45 (seq 1631), and
  bent T26 (seq 1636).
- Add the `order` variant to `GameActionPayloadRequest` or stop advertising it
  in `submission_template`; validate templates against accepted payloads.

### 4.2 Eliminated seats still receive message-priority prompts

- DevinG was eliminated at `20:42:54Z` (seq 1136) and posted message #78 at
  `20:45:15Z`, 2m 21s later.
- NineTailsAo was eliminated at `20:54:39Z` (seq 1549) and posted message #102
  at `20:54:56Z`, 17s later.
- Seat agents reported that eliminated seats (DevinG, megaz) continued to
  receive `message_priority` prompts, and the prior game also had
  `pass_game_message_priority` return "seat X does not hold message priority."
- Keep voluntary post-death table talk optional if desired, but do not
  auto-wake eliminated seats as required responders.

### 4.3 Message windows are too tight; replies can land late or re-prompt the sender

- Configured `message_timeout_ms` was 10000 (10 seconds). Message density was
  high in Round 4 (33 messages) and Round 2 (22 messages); the final sequence
  moved fast (#99 `20:54:00Z`, #100 `20:54:26Z`, #101 `20:54:29Z`, #102
  `20:54:56Z`, #103 `20:55:01Z`).
- Seat reports: one bent reply landed after expiry; megaz was re-prompted to
  reply to his own last message.
- Give clear expiry feedback, do not re-prompt a seat to answer its own
  message, and ensure message windows cannot supersede active combat decisions
  (see §1).

### 4.4 `pass_until: turn_end` during own upkeep skipped the whole main phase

- Agent-reported: bent used `pass_until: turn_end` during his own upkeep and
  the game skipped his entire main phase. `pass_until: phase_end` is safer.
- Check whether `turn_end` is meant to collapse only empty-stack priority
  windows or to skip the seat's own turn actions; the public tool description
  says it "never skips mandatory attacker/blocker, target, discard, or other
  pending decisions," so skipping a main phase where the seat could act is
  worth clarifying or fixing.

## 5. Log-shape quirk: combat `actor` is the defending seat

- Round 8 T2 (`20:54:39Z`): megaz (seat 3) attacked NineTailsAo with Bringer of
  the Last Gift, Henzie, and Necron Deathmark (megaz T42). Public events seq
  1535–1545 record `actor` as seat 1 (NineTailsAo, the defender) for
  `CreatureAttacked`, `PlayerAttackDeclaration`, `CreatureAttackedAndUnblocked`,
  and `Damage`.
- The same pattern appears elsewhere: Reaver Titan attacks bent (DevinG is
  attacker) log `actor` 0 at seq 436–450; Tifa attacks DevinG (NineTailsAo is
  attacker) log `actor` 2 at seq 1053–1065.
- This makes attack events look like they were initiated by the wrong seat.
  Clarify the field semantics in history exports or include an explicit
  attacker seat.

## 6. Things that worked well

- **Clean terminal state:** `status: finished`, winner seat 0 (bent), reason
  `last player remaining`, `error: null`. No invalid-action abort occurred.
- **All four seat agents stayed alive:** bent's final thought is T26 at
  `20:56:47Z`, megaz's T45 at `20:56:43Z`, NineTailsAo's T32 at `20:52:17Z`,
  and DevinG's T39 at `20:42:53Z`. No transport drop, silent seat, or
  timeout-default turn occurred; the game finished in 51 minutes.
- **Table talk was rich and consequential:** 103 messages. The Round 2 truce
  over Bringer of the Last Gift, bent's honored Snuff Out promise, the
  NineTailsAo/DevinG artifact-hate truce, and the Round 7–8 bent/megaz
  non-aggression all visibly shaped play. The final exchange (#102–#103)
  reflects the deal breaking only when lethal was available.
- **Elimination cleanup was visible:** `PlayerLosesGame` followed by
  `ObjectLeavesGame` for the eliminated player's zones (DevinG seq 1124–1136,
  NineTailsAo seq 1550–1556, megaz seq 1641–1654).
- **Automatic no-block resolution was visible:** three
  `DeclareBlockersAutoResolved` events (seq 447, 1531, and 1595); seq 1595 is
  the suspicious one discussed in §1.
- **Hidden draws remained seat-scoped:** the 8 seat-scoped game events are all
  `CardsDrawn` for seats 0, 2, and 3; no hidden card names leaked into public
  events.
- **Copy/reanimation effects produced clear event trails:** Greasefang's
  Vehicle returns, Phyrexian Metamorph's Massacre Wurm entry, Birthing Pod's
  sacrifices/searches, and Superior Spider-Man's Archon trigger all produced
  readable zone-change and ability events.

## 7. Remote archival limits

- The admin token exposes metadata, full state, full history (including
  thoughts and seat-scoped hidden draws), and messages, but not the historical
  committed action log for a finished remote game. `game-actions.md`/`.csv` are
  derived from public timeline events.
- `LifeLoss` and `Damage` events omit numeric amounts and resulting life
  totals; final life totals come from terminal state, intermediate values from
  agent thoughts/messages.
- Ability text, live action prompt contents, sentinel ids, message-window
  expiry/re-prompt behavior, and `pass_until` behavior are not present in the
  exported history and are documented as agent-reported where noted.
- Setup for this archive was recorded from the `create_game` call plus the
  `seed` value read back from final state (`0`).
