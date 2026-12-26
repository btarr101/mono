# QA / bug report — game `012c1a5c-50ea-4083-be75-fac7d136bed6`

Live QA run (2026-12-26) with four seat subagents playing a Commander pod.
Each seat was instructed to log every anomaly it hit (`record_thought` lines
prefixed `BUG:`) and report at game end. This document is the deduped,
consolidated report.

Status: **WIP** — opened as a draft PR so the bugs below can be triaged and
worked on.

## Setup

| Seat | Player | Deck | Commander | Fate |
| ---- | ------ | ---- | --------- | ---- |
| 0 | bent | Anikthea (the coming of 👾) | Anikthea, Hand of Erebos | **Winner** (21 life) |
| 1 | DevinG | Kaalia v2 | Kaalia of the Vast | Eliminated R8 T4 (−1) |
| 2 | megaz | Apes Together Strong 🦍⚔️ | Caesar, Legion's Emperor | Eliminated R8 T4 (−21) |
| 3 | OwenV | Dihada - Oops! All Legendary Humans ($616) | Dihada, Binder of Wills | Eliminated R8 T1 (−9) |

- Four Bracket 3 Moxfield decks (bent + 3 followers).
- `table_talk: turn_start`, `message_timeout_ms: 60000`,
  `action_timeout_ms: 120000`, `base_seed: 0`, `max_turns: 200`,
  `priority_prompt_policy: skip_empty_stack_passes`,
  `simulator_revision: mulligan_v1`.
- The game was resumed once mid-game (replayed 337 actions); TTS was enabled and
  `table_talk` was switched to `significant_event` via
  `POST /api/games/{id}/admin/settings` at one point, then switched back to
  `turn_start` afterwards.
- Final blow: R8 T4 combat, bent's unblocked alpha strike on megaz — Demon of
  Fate's Design (17/17 flying trample) + Anikthea + Calix + Sythis = 30 damage.

## A. Rules-engine bugs

### A1 (High) — `order` action payload is rejected; stack order ends up reversed

- Prompt advertises `submission_template.kind = "order"` (trigger ordering).
- Submitting `{"kind":"order","object_ids":[…]}` fails:

  ```text
  failed to deserialize parameters: data did not match any variant of untagged enum GameActionPayloadRequest
  ```

- Workaround `{"kind":"objects","object_ids":[…]}` is accepted, but the stack
  then resolves in **reverse** of the listed order despite the UI saying
  "leftmost becomes top of stack".
- Recurred on the One Ring graveyard ordering (megaz).
- Also seen: trigger/template object ids `9007199254740991` and
  `9007199254740990` (2⁵³−1, 2⁵³−2), which look like sentinel / overflow values.
- Seen by: bent (thought 72), megaz.

### A2 (High) — Calix constellation trigger applies its counter but stays on the stack (missing-prompt stall)

- After choosing a target for a **Calix, Guided by Fate** constellation trigger,
  the +1/+1 counter was applied immediately (Sythis), yet the ability object
  (570, targeting 786) remained in `stack[1]` across priority passes.
- Metadata showed `priority_seat: 0`, `pending_seat: null`, non-empty stack,
  `updated_at` frozen at `05:12:39Z`; `get_game_actions` returned
  `state: waiting` to seat 0 and no prompt was offered to any seat.
- It **self-recovered** after the 120 s `action_timeout_ms` (recurred after
  casting Weaver of Harmony; recovered again ~20–60 s).
- Likely root cause: the engine does not issue a priority prompt when
  `priority_seat` is set but `pending_seat` is null.
- Seen by: bent (thoughts 88, 89, 92, 94), megaz.

### A3 (Medium) — Duplicate `Lotho, Corrupt Shirriff` trigger + wrong Oracle text

- One cast of Charitable Levy by bent triggered megaz's Lotho **twice**
  (`AbilityTriggered` seq 2331 & 2332 → two Treasures; resolutions seq 2343–2345
  and 2348–2350). Expected: one trigger / one Treasure.
- Engine card text printed "…you lose 1 life and create a Treasure token".
  Real Oracle text: "Whenever one or more players spend mana to cast their
  second spell during their turn, you create a Treasure token."
- Seen by: bent (thought 79), OwenV, megaz.

### A4 (Medium) — Mirari's Wake +1/+1 math inconsistent

- The +1/+1 anthem appeared in `buffs` on every creature, but displayed P/T and
  combat damage ignored it for some creatures:
  - Anikthea 6/6 (should be 7/7)
  - Calix 3/3 (should be 4/4)
  - Sanctum Weaver 1/3 (should be 2/4)
  - Summon: Fenrir 4/3 (should be 5/4)
  - Demon of Fate's Design and Zombie tokens _did_ get the +1.
- Combat damage to DevinG totaled 26 leaving him at 4; with Wake it should have
  been 30 (lethal).
- Seen by: bent (thought 73).

### A5 (Medium) — Calix combat-damage "copy nonlegendary enchantment" trigger no-ops

- Boolean accepted `true`, resolved with an empty stack, but no token was
  created and no enchantment choice was ever prompted.
- Seen by: bent (thought 78).

### A6 (Low) — Spurious Calix constellation trigger on player loss

- Calix triggered and added a stack object as seat 3 lost the game / its
  permanents left (seq 2300–2301); no enchantment entered the battlefield for
  bent at that time. Resolved with no visible effect.
- Seen by: OwenV.

### A7 (Low) — `General's Enforcer` offered as `activate_ability`

- The priority menu lists "Activate General's Enforcer" every window even though
  the card has no activated ability.
- Seen by: megaz.

### A8 (Unconfirmed) — life loss paired with Lotho Treasures

- megaz lost 1 life simultaneously with each Lotho Treasure creation
  (seq 2342 & 2347). Possibly Charitable Levy's own effect; unverified.
- Seen by: OwenV.

### A9 (Unconfirmed) — Calix trigger on stack with `targets: []`

- Once observed; a later targeted Calix trigger resolved normally.
- Seen by: megaz.

## B. Tool / server bugs (agent-facing, not game rules)

### B1 (High, agent-facing) — `get_game_updates` cursor does not advance / replays stale events

- Polling with the returned cursor re-emits the same expired
  `message_priority_expired` / `message_round_closed` events for closed message
  round `2c904761`, stale `current_responder` prompts, and the full `seat_state`
  (one call returned the entire 41-event backlog, including long-expired
  action_ids).
- The cursor only advanced on a call **without** a cursor.
- Wrongful impact: agents concluded the game was dead and abandoned it the
  first time; the engine was actually alive and self-recovered.
- Workaround: poll `get_game_actions` / `get_game` / `get_game_history`.
- Seen by: all four seats.

### B2 (Medium) — Eliminated seat gets `state: waiting` forever

- `get_game_actions` for an eliminated seat returns `state: waiting`
  indefinitely instead of a terminal / spectator state, so the client has no
  direct "you're done" signal (had to infer from `get_game_state` / metadata).
- Seen by: DevinG.

### B3 (Low) — priority prompts sometimes return `prompt: null`

- Seen by: bent.

### B4 (Low) — long-poll for an eliminated seat returns immediately

- `get_game_updates` for an eliminated seat returns immediately instead of
  waiting out `timeout_ms` (minor; arguably useful).
- Seen by: OwenV.

## Checked out as correct

The agents explicitly verified these as rules-correct:

- Final combat math (30 damage), auto-resolving no-legal-block declarations for
  both defenders.
- Merged chapter trigger (The Coming of Galactus II/III) firing once.
- Smothering Tithe on an opponent's draw; Mirari's Wake mana doubling.
- Anikthea's Saga-token copy + chapter I; Binding the Old Gods chapter I.

## Suggested triage order

1. **A1** — `order` payload deserialization failure and reversed stack order.
2. **A2** — missing priority prompt when `priority_seat` is set and
   `pending_seat` is null (root of the apparent soft-lock).
3. **B1** — `get_game_updates` cursor regression (agents depend on it to wait).
4. **A3 / A4** — Lotho double-trigger + wrong text; Mirari's Wake buff math.
5. Remaining low / unconfirmed items (A5–A9, B2–B4).
