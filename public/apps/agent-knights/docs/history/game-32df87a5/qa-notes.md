# QA notes — game `32df87a5-ab05-42b1-80c6-b9e23de76865`

This file is self-contained: all findings below are supported by the data in
this folder (`transcript.md`, `game-actions.md`/`.csv`, `logs/timeline-events.jsonl`,
`logs/thoughts.md`, `logs/game.json`).

## 1. Critical operational issue: megaz seat agent dropped before elimination

**What happened**

- megaz's last recorded thought is **T75 at `2026-12-20T12:01:45.873Z`**:
  *"Equip Skullclamp to Soldier token 717 to draw two more cards."*
- A final megaz action pair appears at `12:03:46Z` (Reflecting Pool /
  Skullclamp activations, seq 2413/2415). After that there are no further
  megaz thoughts, messages, spell casts, or attacks.
- megaz was not eliminated until **`12:41:16Z`** (seq 2876), 37+ minutes later.
- In round 11, megaz's turn at `12:22:37Z` and megaz's turn at `12:27:56Z`
  both passed with no casts or attacks, consistent with automated timeout
  default submissions. NineTailsAo was then able to attack into an empty board.
- The seat agent process had hit an external transport error
  (`connection closed before message completed`); its partial output ends with
  the Skullclamp equip messages above.

**Why it matters**

- The user's explicit requirement for this run was: **if any agent dies or
  stops before its seat is dead, restart all agents**. Here the seat was not
  dead and the game continued with a passive megaz for ~37 minutes.
- The failure was not surfaced to the orchestrator until the spawn call
  returned at the end of the game, so no mid-game restart could be triggered.

**Suggested follow-up**

1. Monitor subagent liveness during play (heartbeat/thought/action cadence)
   and alert the parent when a seat stops acting while alive.
2. Expose seat-agent errors as soon as they happen rather than only on final
   result delivery.
3. When a seat goes silent while alive, pause the game or trigger a full-table
   restart prompt instead of letting the action timer auto-pass its turns.

## 2. Critical gameplay issue: bent's blocker declaration was not accepted

**What happened**

- Round 9, `2026-12-20T11:37:36Z` → `11:40:41Z`: megaz attacked bent with
  nine creatures. Public events show nine `CreatureAttackedAndUnblocked`
  events (seq 1943–1951), then nine `Damage` / `LifeLoss` events (seq
  1952–1969), then `PlayerLosesGame` for bent at seq 1970.
- bent was at 21 life and took enough unblocked damage to drop to **-6**.
- bent's final thought T44 (`11:41:10Z`) says he requested three blocks
  (`636→476`, `638→608`, `633→626`) that would have prevented 14 damage and
  left him at ~7–8 life, but the submission was not accepted before the
  blocker window expired or was superseded by the round-boundary message
  window.

**Assessment**

- The active combat decision should outrank optional table-talk prompts, and
  blockers should not be silently dropped on timeout while a message window is
  competing for the seat's attention.
- At minimum, the game should surface a rejected/expired blocker submission
  clearly and give the seat a chance to resubmit before applying lethal damage.

## 3. Rules/engine anomalies

### 3.1 +1/+1 counter ignored in -X/-X death check (Toxic Deluge killed Ghen)

- NineTailsAo's T61 (`12:13:32Z`): *"Cast Toxic Deluge with X=4 … my Ghen
  (4/5) and Overlord (6/6) survive the -4/-4 … I pay 4 life (to 23)."*
- Public events: `Toxic Deluge` resolved at seq 2463 (`12:13:40Z`), then
  `ZoneChange: Ghen, Arcanum Weaver` at seq 2464 — Ghen died, and later
  returned to the command zone/recast (seq 2488, 2650).
- If Ghen was 3/4 with a +1/+1 counter (from the earlier Deflecting Swat
  interaction), -4/-4 should leave it at 0/1 and alive. The engine appears to
  have applied the counter incorrectly in the toughness/death check.

### 3.2 Elesh Norn inconsistent ETB trigger doubling

- NineTailsAo's T72/T73 expected Elesh Norn to double Overlord of the
  Mistmoors's attack trigger (four Insects).
- Public events at seq 2659–2675 show Overlord attacked, `AbilityTriggered:
  Overlord of the Mistmoors` fired once, two `Insect Token` permanents entered
  (seq 2672–2673), and they were not marked as attacking/tapped in the entry
  sequence.
- By contrast, Elesh Norn correctly doubled Saga chapters (e.g. Tymaret Calls
  the Dead and The Cruelty of Gix) and Caesar's attack reflexive trigger per
  NineTailsAo's T84–T86. The inconsistency is specific to the Overlord attack
  trigger/token entry.

### 3.3 Hashaton trigger stranded on cleanup discard

- DevinG's T34 (`11:53:19Z`): discarding **Massacre Wurm** in cleanup should
  trigger Hashaton and create a tapped 4/4 Zombie copy with a -2/-2 ETB.
- Public events: `CardDiscarded: Massacre Wurm` at seq 2166 and
  `AbilityTriggered: Hashaton, Scarab's Fist` + `StackObjectAdded` at seq
  2167–2168, then cleanup ended at seq 2169 (`11:53:21Z`) with no resolution
  and no Zombie token entering. The trigger was stranded when cleanup ended.

### 3.4 Other agent-reported rules/engine issues

These were reported by seat agents and are worth triaging; they are not all
disambiguated from public history alone:

- **Shorikai, Genesis Engine:** its `{2}, {T}` draw-two/discard ability was
  reportedly payable with a single Plains, also created a Pilot token, and was
  activatable while Hashaton was still on the stack.
- **Path of Ancestry:** repeatedly produced off-color mana for costs.
- **Ajani, Nacatl Avenger:** activation in second main reportedly dealt 22 life
  loss straight to DevinG from 20 life (eliminating at -2). Verify damage source,
  amount, and whether life loss should be tied to a creature damage event.
- **Death Is Irrelevant:** end-step assimilation trigger surfaced as a
  "target to move" prompt mid-combat, then resolved at end step.
- **The Cruelty of Gix chapter I:** only offered creature/planeswalker cards
  from the opponent's hand (3 of 7 cards) rather than any nonland card.
- **Phase skip:** after resolving a spell in first main, the game jumped
  straight to declare attackers, losing the postcombat main window (reported
  by NineTailsAo).
- **Cards shown castable without sufficient mana:** selecting them produced a
  silent no-op.

## 4. API / UX issues

### 4.1 Eliminated seats still get message-priority prompts

- bent was eliminated at `11:40:41Z` but posted message **#161** at
  `11:41:00Z`.
- DevinG was eliminated at `12:00:54Z` but posted message **#166** at
  `12:22:59Z`.
- Agents reported eliminated seats continuing to receive `message_priority`
  prompts and `pass_game_message_priority` sometimes returning "seat X does
  not hold message priority".
- Keep voluntary post-death table talk if desired, but do not auto-wake
  eliminated seats as required responders.

### 4.2 Prompt expiry and staleness

- Agents reported several prompts expiring in 3–5 seconds or going stale.
- megaz's seat reportedly stalled for 2+ minutes on individual prompts and
  several minutes in cleanup/discard.
- Combined with the blocker-window incident (§2), decision deadlines need
  clearer priority, warning, and rejection feedback.

### 4.3 Blocker submission shape ambiguity

- The blocker `submission_template` reportedly showed only `blockers[1]` as a
  pair, which is ambiguous when declaring multiple blockers (multi-block needs
  an array of `{blocker, attacker}` pairs).

### 4.4 `order` prompt payload rejection

- bent (T30) and NineTailsAo (T32) recorded having to try alternative payload
  shapes because `{"kind":"order"}` was rejected; using the `objects` shape
  worked.

## 5. Things that worked well

- **Game reached a clean terminal state:** `status: finished`, `outcome:
  winner seat 1 reason last player remaining`, `error: null`. No invalid-action
  abort occurred.
- **Table talk was rich and consequential:** 166 messages; round 7 alone had
  61 messages of real negotiation around Anikthea, Elesh Norn, and megaz's
  board. The anti-DevinG opening, the "kill Norn for a truce" deal, and the
  Flawless Maneuver archenemy pivot all read like real Commander politics.
- **Automatic no-block resolution was visible:** 7
  `DeclareBlockersAutoResolved` events; the lethal Round 11 attacks against
  megaz auto-resolved cleanly and visibly.
- **Hidden draws remained seat-scoped:** the 9 non-public game events were all
  `CardsDrawn` for the drawing seat only.
- **Graveyard/reanimation engine worked cleanly for NineTailsAo:**
  Death Is Irrelevant assimilated Myrel and Caesar with visible zone changes,
  and Elesh Norn's doubling of Saga/Caesar triggers produced the final lethal
  sequence.

## 6. Remote archival limits

- The admin token exposes metadata, full state, full history (including
  thoughts and seat-scoped hidden draws), and messages, but not the historical
  committed action log for a finished remote game. `game-actions.md`/`.csv` are
  derived from public timeline events.
- `LifeLoss` and `Damage` events omit numeric amounts and resulting life
  totals; final life totals come from terminal state, intermediate values from
  agent thoughts/messages.
- Setup for this archive was recorded from the `create_game` call plus the
  `seed` value read back from final state (`0`).
