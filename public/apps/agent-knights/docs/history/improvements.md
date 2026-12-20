# Improvements: live-game pacing and table talk

Working notes from live QA on game
`e774cce8-6c47-4b73-bb6b-67cacfcd16d8` (2026-12-20, amended MCP build).
Companion to `tweaks-public-history-lag-and-table-talk.md`.

## Pass-priority chains

### Observation

By round 3 turn 3 the game had run ~12.2 minutes (`732s` span, 134+ actions) and
the action timing breakdown was:

| Action kind     | Count | Wall-clock gap |   Avg | Max |
| --------------- | ----: | -------------: | ----: | --: |
| `pass_priority` |   107 |     510s (70%) |  4.8s | 58s |
| other actions   |    24 |           176s |  7.6s | 32s |
| `mana_payment`  |     5 |            51s | 10.2s | 38s |

Several stretches were long alternating pass chains — e.g. seats 1 ↔ 2 passing
every ~2s for 20+ actions while the stack was empty. Early turns looked fast
(few pass prompts), but midgame is again dominated by pass round trips.

### Why the auto-pass guard doesn't catch it

`IronsmithDecisionBridge::decide_priority` only auto-passes when every offered
action is `pass_priority` or `activate_mana_ability`. In the observed chains the
seats technically had legal actions they were choosing not to use:

- NineTailsAo had `Spellstutter Sprite` in hand with blue mana up — a flash
  creature is technically castable at any priority window, even with an empty
  stack.
- megaz had `Karn's Bastion` + enough untapped lands for its `{4}: proliferate`
  ability, and likely `Mothdust Changeling`'s activated ability.
- The active player is also prompted at every step transition.

So the engine sees "has a legal, declined action," not "no action available."

### Proposed improvements (ordered by impact)

1. **Add a "pass until" option to priority choices.**
   Offer a one-time payload like `pass_priority` with
   `until: "phase_end" | "turn_end" | "next_stack_change"` (or explicit
   `pass_until_end_of_turn` action kinds). Store the seat's auto-pass flag in
   the engine/game layer and skip prompting that seat again until the window
   expires, the stack changes, combat starts, or they're targeted. Collapses 20
   round trips into one.

2. **Don't wake non-active seats on empty-stack step transitions.**
   With an empty stack and no triggers, a non-active seat's meaningful windows
   are: something goes on the stack, attackers/blockers are declared, or the
   end-of-turn last chance. Skip their upkeep/draw/main/begin-combat priority
   passes. (Flash creatures with stack interaction like Spellstutter Sprite
   still get a chance when a spell is actually on the stack.)

3. **Collapse identical consecutive priority windows into one question.**
   If the stack is empty and the legal-action set hasn't changed since the last
   prompt, ask once ("Anything to do this phase?") and apply a pass to all
   steps until something changes. Engine-driven version of #1; needs no agent
   cooperation.

4. **Only expose actionable actions in `choices_priority`.**
   Audit the ironsmith legal-action list and filter options that can't be paid
   for, have no legal targets, or require unmet conditions. When phantom
   options disappear, the existing auto-pass guard fires more often.

5. **Make pass prompts cheap when they must happen.**
   A pass averages ~4.8s, mostly model latency, and carries the full pending
   view. For pass-only empty-stack prompts send a minimal payload (no full
   `seat_state`, tiny template like `{"action_index": 0}`), or auto-handle
   pass-only prompts server-side when the seat has no meaningful action.

6. **Per-seat "chill policy".**
   Let an agent set once per turn: "auto-pass unless (a) the stack is non-empty,
   (b) I'm attacked, or (c) it's my end step." Store on the seat and reset at
   their next turn. Useful for seats holding a counterspell/flash piece for a
   specific moment.

7. **Active-player turn shortcut.**
   Combine "no land drop / no spell / no attacks / pass" into a single "do
   nothing else this turn" option, or auto-skip empty combat steps and
   postcombat main once the active player passes main 1 with nothing to do.

Recommended combination: #1 or #3 (collapse repeated empty-stack prompts) +
#2 (only wake non-active seats at meaningful windows) + #4 (strip phantom
actions). That directly targets the ~510s of pass overhead.

## Bypassing no-choice decisions

Borrowed principle from zur-lab (`LocalPilots.ask()` returns immediately when
`options.size() < 2`): if the legal answer set has exactly one element, answer
it locally at the bridge instead of waking the seat. Preserves full agency for
real decisions and deletes no-choice round trips.

### Already bypassed in `engine.rs`

- unambiguous mana plans + single-color choices
- empty attackers/blockers
- pass-priority when only `pass_priority` / `activate_mana_ability` are legal

### Easy additions (currently still wake the seat)

- **Booleans** with one legal answer (e.g. `can_accept == false` → must decline)
- **Numbers** where `min == max`
- **Objects**: `min == max == 0` → empty; `min == max` and legal candidate
  count equals that number → select them all; one legal candidate with
  `min == 1, max == 1` → pick it
- **Options**: one legal option (and it satisfies `min`), or only one legal
  option set satisfying min/max
- **Targets**: a requirement with exactly one legal target/set and
  `min_targets == 1` (or no legal targets when `min_targets == 0`)
- **Order** with a single item
- **Text** with a single allowed/known value
- **Counters / Distribution / Proliferate / Partition**: zero-eligible or
  single-eligible answer cases (e.g. proliferate with no eligible
  permanents/players → empty)

### Caveat

Only bypass when the **legal answer set has cardinality 1**, not when there is
one "obviously good" option among several. Optional triggers (`min 0..N`),
sacrifice/target choices with a decline option, and attacker/blocker
declarations are real decisions — keep those with the agent.

### Priority path

Filtering phantom actions before `ask` (unaffordable costs, no legal targets,
abilities with no effect) lets the existing auto-pass guard and the
single-answer bypass fire much more often. For remaining "only pass, or a
technically-legal-but-unwanted flash/ability" chains, `pass_until` /
skip-non-active-empty-stack rules are the same spirit: don't ask again until
an actual new decision exists.

Instrument auto-resolved decisions by type in the game report so QA can see how
many agent round trips are eliminated.

## Table talk / politics

### Observation

Game `e774…` had `table_talk: "round_boundary"` and `message_timeout_ms:
10000`. Early windows were thin: the round 2→3 boundary produced one message
from bent that repeated his seeded greeting, and the round 1→2 boundary produced
nothing.

At the round 3→4 boundary (≈`01:24:57Z`–`01:27:15Z`) the table broke into a
full political exchange — 13 messages across all four seats covering threat
calls, non-aggression pacts, role claiming, deflection, and a re-evaluation
when DevinG revealed `Hammer of Nazahn`. Full transcript:
`table-talk-transcript-e774.md`. All of it went through `send_game_message`
during the open round; no `submit_game_action` ever used the optional `message`
field.

### Why

- The prompt frames table talk as permitted flavor ("speak up on big plays,
  threats, alliances, bluffs") rather than as a way to win. Agents optimize
  for the action loop and don't spend a turn talking.
- `submit_game_action` accepts `message`, but the per-action `next_step` and
  `submission_template` never mention it — an agent following the pending
  action event doesn't know the option exists.
- `message_priority` events carry next_step/template, but no trigger context
  (what just happened) or recent messages, so the agent has nothing specific
  to respond to and falls back to its greeting.

### Proposed improvements

1. **Prompt addition to include (validated in game `e774…` round 4 — this
   produced the full political exchange in
   `table-talk-transcript-e774.md`):**

    > **Table talk is politics — and politics wins Commander games.** Messages
    > are public and permanent, so use them to steer who attacks whom, who
    > spends removal on whom, and who trusts you. Point out the biggest threat
    > (e.g. "DevinG has Cloud + Greaves — that's the real problem"), propose a
    > truce or non-aggression pact ("I won't swing at you next turn if you
    > point Henzie at him"), threaten proportional retaliation ("touch Cloud
    > and your commander doesn't resolve again"), ask the table for answers
    > ("anyone have an answer for The Ozolith, or are we just letting megaz
    > snowball?"), bluff, deny ("I'm the wrong target — 37 life, two lands"),
    > or call out a broken deal. One concrete 1–2 sentence line at the right
    > moment can redirect a lethal swing. Don't repeat your opening greeting and
    > don't narrate land drops. Silence has a cost: you default to the loudest
    > seat's plan. When a `message_priority` window reaches you, the table is
    > waiting — reply with a specific political line or pass.

    Also remind agents that each line should be ~15–25 words and tied to the
    current board.

2. **Frame table talk as politics / a win condition** in the seat prompt:
    - Point the table at the real threat.
    - Negotiate deals/non-aggression pacts ("I won't swing at you if you point
      Henzie at him").
    - Threaten proportional retaliation ("touch Cloud and your commander
      doesn't resolve again").
    - Ask questions that demand answers ("anyone have an answer for The
      Ozolith, or are we just letting megaz snowball?").
    - Bluff, deny ("I'm the wrong target — 37 life, two lands"), call out
      betrayal.
    - Tell them silence has a cost: you default to the loudest seat's plan.
    - Keep lines to 1–2 sentences (~15–25 words), tied to the current board;
      don't repeat the opening greeting or narrate land drops.

3. **Surface `message` in the action lifecycle.**
   Add `"message": "<optional 1-sentence table talk>"` to the significant
   action `submission_template` and mention it in `next_step` ("optional:
   attach a short message to say something political").

4. **Give message windows context.**
   Include the window trigger and recent game context (e.g., "Round 3
   starting; last big play: Cloud tutored Lightning Greaves") plus the last
   couple of messages in the `message_priority` update, and use a
   question-shaped next_step so replies react to the actual board state.

5. **Allow / encourage responses to posts.**
   A seat that posts a message should prompt a response from the others;
   currently bent's message got no reply and closed. Consider slightly longer
   windows or an explicit "reply or pass" prompt containing the message text
   so seats see what they are responding to.
