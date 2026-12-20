# Bug: eliminated seat still prompted for Oona's Blackguard discards

Live QA on game `e774cce8-6c47-4b73-bb6b-67cacfcd16d8` (2026-12-20, Round 8,
Turn 3, NineTailsAo's combat damage step).

## What happened

- NineTailsAo attacked megaz (seat 1) with 10 flyers. Combat damage at
  `05:32:33.705Z` dropped megaz to **-1 life**; `PlayerLosesGame` for seat 1 is
  timeline seq **1905**, and all of megaz's permanents left the game.
- The same damage created **14 Oona's Blackguard triggers** (creatures with
  +1/+1 counters dealing combat damage; doubled by Roaming Throne), stacked at
  `05:32:36.779Z` (seq 1937–1950).
- Each trigger asks megaz for a discard (`Objects` choice). After elimination
  megaz has submitted `{"Objects":[586]}` **nine times**:
  seq **1223, 1225, 1227, 1229, 1231, 1233, 1235, 1237**, …, every 20–45
  seconds. Every submission picks the **same object id 586**.
- NineTailsAo submits `PassUntil: next_stack_change` between each prompt
  (seq 1222, 1224, …); the only other activity is the repeated prompts.
- At `05:36:22Z` the game is still `running`, still in **combat damage step**,
  `pending_seat: 1` (the eliminated player), with 14 Blackguard triggers having
  been stacked and 8+ discard prompts resolved. The agent journal fills with
  duplicates: thoughts 38–42+ ("Eliminated; discarding to Oona's Blackguard
  trigger.").

Expected:

- A seat that has lost the game must not receive new pending actions.
- Triggers whose effect asks a player who has left the game to discard should
  be removed or resolve without a prompt; they certainly should not ask the
  eliminated seat repeatedly.
- Objects belonging to an eliminated player should not be offered in choice
  candidates (`Objects:[586]` every time), or the public state should show why
  it is still selectable.

## Impact

- **Pacing stall:** 14 identical prompt cycles at ~20–45 s each; the game has
  been frozen in combat damage step for 3+ minutes and is still going.
- **Wasted model turns / journal spam:** the eliminated agent keeps waking and
  journalling "discarding to Oona's Blackguard trigger" lines.
- **State inconsistency:** public state shows megaz at hand 0 / library 0 / no
  board objects, yet the engine still offers object `586` for discard on every
  prompt (possibly the same card never leaving the zone, or a stale object from
  the eliminated player's hand).

## Red herring: `pass_until` did NOT skip declare blockers

megaz's final summary thought (thought 39) blames `pass_until
next_stack_change` for a missing declare-blockers prompt. The action log says
otherwise:

- All 10 attackers have flying (Alela, Oona's Blackguard, Blightwing Bandit,
  Shadow Puppeteers, and six Faerie Rogue tokens). megaz's creatures were Wick
  2/4, Universal Automaton 7/7, Azure Beastbinder 1/3, Nezumi Shadow-Watcher
  1/1, Drainpipe Vermin 1/1 — none have flying or reach, and Mothdust Changeling
  (his only way to gain flying) had already been sacrificed to Wick on turn 2.
  Universal Automaton has **changeling** (every creature type), not flying.
- With zero legal blocks, `auto_blockers_choice`
  (`agent-knights-mtg/src/decision.rs:137-140`) returns an empty declaration
  and `decide_blockers` never wakes the seat. That is correct MTG behavior.
- Timeline: declare blockers auto-resolved at `05:32:26.797Z`
  (10× `CreatureAttackedAndUnblocked`); megaz's last `PassUntil` during the
  trigger batch was seq 1186 (`05:23:51Z`), his actions at 1216 (`05:31:46Z`)
  and 1219 (`05:32:26Z`) were plain `Priority` passes, and his
  `PassUntil: next_stack_change` (seq 1220) was committed at `05:32:33.581Z`,
  **after** blockers and 0.12 s before damage.
- Minor related wrinkle: `auto_pass_expired` in
  `agent-knights-mtg/src/engine.rs:679-698` returns `false` for
  `PassUntil::NextStackChange` while the turn and stack fingerprint are
  unchanged, so once submitted with an empty stack it persists across
  phase/step changes until a stack object appears or the turn ends. That only
  affects priority windows, never attacker/blocker declarations.

## Suggested fix / coverage

1. When a seat loses, clear/disable pending actions for that seat and exclude
   eliminated seats from future pending-seat selection.
2. Triggers that refer to a departed player ("that player discards a card")
   should be dropped or resolve without prompting that player.
3. Filter choice candidate objects against the live game state so objects
   owned by an eliminated player cannot be submitted repeatedly.
4. Regression test: lethal combat damage with several attack/damage triggers
   that would make the eliminated player discard (e.g. Oona's Blackguard) —
   assert no pending action is addressed to the eliminated seat, the stack
   resolves, and the game advances to the next step/turn.
5. (UX, optional) emit a seat-visible note when declare blockers auto-resolves
   because no legal blocks exist, and state in the prompt docs that
   `pass_until` only skips priority windows, never mandatory declarations.
