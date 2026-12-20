# Improvements round 2

Follow-up notes from live QA on game
`e774cce8-6c47-4b73-bb6b-67cacfcd16d8` (round 7+, post resume). See
`improvements.md` for the first round of proposals.

## 1. Remove the unused `message` field from `submit_game_action`

### Observation

- Across the whole game there are **195 table-talk messages**, all posted through
  `send_game_message` during message-priority windows.
- **Zero** `submit_game_action` submissions used the optional `message` field.
- The field adds schema/tool-call bloat and an untested error path:
    - `SubmitGameActionRequest.message` (`dto/requests.rs`)
    - `SubmitGameActionResponse.message` / `message_error` (`dto/responses.rs`)
    - message-posting branch in `submit_game_action` (`server.rs:404-445`)
    - prompt guidance to "attach a short `message` to `submit_game_action`"
      (`prompts/seat-agent-prompt.md`, `prompts/server-instructions.md`,
      `prompts/submit-game-action.md`)
    - `submission_template`/`next_step` deliberately never advertised it (which is
      likely why no agent used it), so it is pure dead weight in the API surface.

### Proposal

Delete the `message` field and response fields/error path, and remove the
prompt references. Keep `send_game_message` + message-priority windows as the
single table-talk path. Update `p6_mcp` / `mcp_game_flow` tests and READMEs.

## 2. Pass-priority prompts are still ~2/3 of actions

### What the post-resume data shows

After the `SkipEmptyStackPasses` policy landed and the game resumed at
`02:23Z`:

- Overall post-resume: ~186–260 actions, ~128–167 `pass_priority` actions
  (~65–69% of actions).
- By seat (whole game): megaz **208** pass prompts, NineTailsAo 96, DevinG 35,
  bent 11. megaz is the main victim, mostly holding instant-speed/activated
  options he never uses.
- The new policy is working where it applies, but it leaves several holes:

1. **Active player is never skipped.** `should_skip_non_active_flags` only
   applies to non-active seats; the active player is still asked on every
   empty-stack step transition if they have any non-pass legal option (land
   play, flash creature, activated ability).
2. **Combat and Ending phases are explicitly excluded**
   (`!matches!(phase, Phase::Combat | Phase::Ending)`), so non-active seats get
   prompted at every empty-stack combat/ending sub-step (begin combat, declare
   attackers, declare blockers, damage, end combat, end step).
3. **The repeat-pass signature includes `phase`**
   (`priority_signature` has `turn_number`, `phase`, and the action labels), so
   a pass in one step never suppresses the same pass in the next step/phase.
4. **Phantom actions still count as non-pass options.** `filter_proven`
   only removes unpayable actions; a held flash creature or useless activated
   ability still keeps a seat "interesting" at every window, and the
   single-option bypass is not implemented yet (see `improvements.md`).

### Suggested fixes, in order

Quick summary for implementation:

1. Add a `pass_until` priority choice (`phase_end` | `turn_end` |
   `next_stack_change`); store a per-seat auto-pass flag and don't wake that
   seat until the flag expires.
2. Broaden empty-stack auto-skip: skip active-player intermediate step
   transitions when their meaningful action set hasn't changed; skip
   non-active empty-stack combat sub-steps except one response window at
   declare blockers + end step.
3. Drop `phase` from `priority_signature` so a pass is reused across steps in
   the same turn while the stack is empty and the non-pass option set is
   unchanged.
4. Finish the single-legal-answer bypass from `improvements.md` so the
   existing all-pass guard fires more often.
5. Instrument priority prompts by seat/phase/offered action kinds to see why
   seats are woken; keep minimal-payload pass prompts as a fallback.

Details:

1. **Add an explicit `pass_until` choice** (recommended; preserves agency).
   Let a seat answer a priority prompt with `pass_until`:
    - `phase_end` | `turn_end` | `next_stack_change` (or a boolean flag
      `auto_pass_rest_of_turn`).
      Store the seat's auto-pass flag in the bridge; do not wake that seat again
      until the window expires (new stack object / targeted / attacked / next turn
      / end step for last-chance interaction). One round trip instead of 20+
      declines, and it works even when the seat technically has flash/ability
      options it doesn't want to use.

2. **Broaden empty-stack auto-skip without removing choices**:
    - For the **active player**: skip empty-stack intermediate combat sub-steps
      and other phase-transition priority windows when their meaningful action
      set hasn't changed since their previous pass. Only prompt at points where
      something new exists: land/spell options in main phases, attack
      declaration when they have legal attackers, or when a new card/trigger
      appears.
    - For **non-active seats**: with an empty stack, prompt once per combat
      (e.g. declare-blockers/response window) instead of at all five combat
      sub-steps, and once at end step for last-chance instants/flash. Keep full
      prompts whenever the stack is non-empty or a trigger/combat block decision
      directly involves them.
    - Do not wake non-active seats at begin-combat/declare-attackers/damage/
      end-combat/cleanup with an empty stack.

3. **Reuse the pass signature across phases.** Drop `phase` from
   `priority_signature` (and ideally key on `(turn, stack_state, set of
non-pass actions)`). If a seat passed the same option set earlier in the
   turn while the stack stayed empty, auto-pass it through subsequent
   empty-stack steps until the action set changes or the turn ends. This is
   the engine-side version of `pass_until` and needs no agent cooperation.

4. **Finish the no-choice bypass.** Implement the single-legal-answer rules
   from `improvements.md` across all `decide_*` methods, and keep stripping
   phantom actions in `filter_proven_priority_context` so more seats end up
   with only `pass_priority` in their choice list (which the existing guard
   already skips).

5. **Instrument prompt causes.** Log/count every priority prompt by seat, phase,
   and action kinds (`pass_priority` + what else was offered). As is, we can
   only see passes chosen, not why the seat was woken. That will show whether
   the remaining prompts are active-player step walks, combat/ending holes, or
   a specific seat's lingering flash/ability option.

6. **Fallback if prompts remain:** make pass-only prompts cheap — omit the
   full `seat_state` snapshot and send a minimal pending view, so a pass costs
   near-zero tokens/latency instead of a full model turn.

### Expected result

If `pass_until` (#1) or signature reuse (#3) lands, the majority of the
208/96/35 pass prompts should disappear with no loss of legal options. If #2
also narrows combat/ending windows, the pass share should drop from ~65–69%
toward the low double digits; combined with #4 (single-answer bypass) it
should be small enough that the remaining decisions are all real.

## 3. Mechanical cost steps journal thoughts

### Observation

- In round 8 turn 1 (03:14Z), bent cast The Great Goblin and paid its hybrid
  pips one at a time. Those mechanical cost choices each produced a `thought`
  entry:
    - thought 22 (03:14:04Z): "Pay hybrid pip with black mana; keep red open
      for Impulsive Pilferer-related options if needed."
    - thought 23 (03:14:07Z): "Pay the second hybrid pip with red mana, using
      my Mountain-capable land."
    - backing actions: `Options` seq 1066/1067, then `ManaPayment` (Auto)
      seq 1068 — so these are not even the final payment decision.
- The seat-agent tool contract says `thought` is optional/ignored for
  non-significant submissions (only `pass_priority` and `mana_payment` are
  excluded from the requirement), so these entries are either the agent
  calling `record_thought` explicitly for cost steps or the server journaling
  a supplied `thought` on an `Options`/`ManaPayment` submission.
- Effect: the journal is diluted with pip-level bookkeeping. Real plan thoughts
  (e.g. bent's thought 21: cast Great Goblin, then swing everything at
  NineTails per the deal with megaz) get buried between "pay this with
  black" lines.

### Proposal (prompt-level, plus a cheap guard)

- Prompt adjustment: tell seat agents not to call `record_thought` and not to
  supply a `thought` for mechanical cost payment / single-choice selections;
  reserve thoughts for decisions with real strategic content (turn plan, attack
  targets, what to keep/discard, deal compliance).
- Cheap server guard: when a submission is an `Options`/`ManaPayment` cost
  step (or any non-significant action), ignore/drop the attached `thought`
  even if the agent sent one, matching the existing behavior for
  `pass_priority`.
- Keep this small; no schema or API change, just prompt wording plus the
  existing non-significant filter extending to cost-choice payloads.

## 4. Replace the per-call JWT with a short seat handle

### Observation

- Seat agents have to reproduce their `seat_token` on every tool call
  (`prompts/seat-agent-prompt.md:3`, `prompts/server-instructions.md:5`).
- That token is a full HS256 JWT (`RawClaims` in
  `crates/shared/agent-knights-core/src/tokens.rs:165-175`: `iss`, `game_id`,
  `role`, `seat`, `iat`, `exp`, `jti`) — ~220–260 chars of base64url.
- Over a long game the agents drift on it: mistyped/corrupted tokens fail
  verification with an opaque `InvalidToken`, and `resolve_seat_token`
  (`crates/simulator/adapters/agent-knights-mcp/src/server.rs:146-151`) only
  accepts the explicit string with no fallback or recovery hint.
- The shared stdio MCP server has no per-subagent caller identity, so the
  token cannot be hidden in a server-side session — but it does not need to be
  250 characters either.

### Proposal: short seat handles

Give each seat a compact handle at game creation and accept it anywhere a
`seat_token` is accepted today. Goal: agents copy ~25 characters instead of a
JWT, and the handle is small enough to appear inline in pending-action updates
so it is always one line away.

Suggested shape:

- Format, e.g. `ak1.e774cce8.2.7f3a9c2d` — version prefix, short game id
  (first 8 hex chars fine; full id when parsing, expand via the games lookup),
  seat index, 32-bit authentication tag. ~25 chars, unambiguous alphabet
  (lowercase base32/base36, no `l/1/o/0` confusion) so copying is forgiving.
- Two implementation options, both fine:
    1. **Stateless HMAC (preferred):** tag = first 4–8 bytes of
       `HMAC-SHA256(signing_secret, "ak1-seat" || full_game_id || seat || exp)`.
       Server verifies the tag and looks up the game by the short prefix (or
       the full id embedded); no new storage. Carries expiry like the JWT.
    2. **Store-backed opaque handle:** random handle stored (hashed) in the
       existing SQLite store next to the game, mapped to `(game_id, seat, exp)`.
       Easier revocation, needs a table/column and migration.
- Keep the JWT internally for admin/spectator tokens and for full seat tokens;
  the handle is an additional accepted credential format, not a replacement.
- Backward compatibility: `Token::new`/`TokenSigner::verify` accept either a
  JWT or a handle (sniff the `ak1.` prefix). Existing games with only JWTs keep
  working.

### Touchpoints

- `tokens.rs`: issue/verify handle; add `verify_seat_handle` / expiry mapping;
  optional helper to derive the handle from `(game_id, seat, ttl)`.
- `dto/responses.rs` `CreatedGameResponse` (and `ResumeStatusResponse`):
  return `seat_handles: Vec<String>` per seat (keep `seat_tokens` for hosts).
- `server.rs` `resolve_seat_token` / `resolve_seat` / `resolve_viewer_game`:
  accept handle form in `seat_token` (and viewer `token` if easy); map
  handle → claims before `game.seat(&token)` and `verify_token` paths.
- Include the seat's handle in `get_game_actions` / pending-action payloads
  (or at least the bootstrap) so a long-context agent can always re-read it
  without scrolling to the original prompt.
- `ensure_no_token_leak`: also reject literal seat handles in thoughts/messages
  (currently only `contains_jwt_like`).
- Prompts (`seat-agent-prompt.md`, `server-instructions.md`): say to pass
  `seat_handle`/`seat_token` (short handle) and drop the `game_id` requirement
  from seat calls when the handle already encodes it.

### Quick wins to bundle with it

- On invalid/expired token or handle, return an actionable error: "seat_token
  invalid — copy the token/handle verbatim from your seat prompt or the
  pending action view" instead of bare `InvalidToken`.
- Trim surrounding whitespace/quotes and accept a `Bearer ` prefix before
  verification, to absorb copy artifacts.

### Acceptance criteria

- `create_game` (and `get_resume_status`) returns one short handle per seat;
  every seat tool works with that handle alone (no `game_id` required).
- A handle from the wrong game or seat is rejected (`WrongTokenScope`), and
  expired handles fail.
- Full JWT tokens still work exactly as before; existing tests and games
  unaffected.
- A corrupted one-character handle fails cleanly with the new actionable
  error message.
- Seat handles do not appear in thoughts or messages (leak guard updated).

## 5. Repeated optional triggers prompt one at a time

### Observation

- Round 8 turn 3: NineTailsAo attacked megaz with 10 creatures while
  Shadow Puppeteers and Roaming Throne (doubling triggers) were on the board.
  That produced **20 Shadow Puppeteers triggers** at once (05:12:59Z):
  "Whenever a creature you control with flying attacks, you may have it become
  a red Dragon with base power and toughness 4/4 in addition to its other
  colors and types until end of turn."
- Every copy is its own `Boolean` decision. Each one costs a full agent
  round-trip for NineTailsAo, then a `PassUntil: next_stack_change`, a
  priority prompt for megaz (who passes), and the next copy:
    - actions 1187–1213: `{"Boolean":false}` → `PassUntil: next_stack_change` →
      megaz `Priority` 0 → repeat, roughly every 35–80 seconds.
    - declare-attackers did not finish for ~17½ minutes (05:12:59Z → 05:30:36Z
      and still had 2 triggers left on the stack).
    - `PassUntil: next_stack_change` does not help because every trigger
      resolution is itself a stack change.
- Journal spam: thoughts 36–53 are ~18 near-duplicates ("Decline Dragon
  transformation; no combat impact." / "Decline."). The real plan thought 33
  ("Alpha strike: all 10 flyers at megaz for 22 power") is buried under the
  repeats.
- Same doubling hit the ward trigger earlier: Roaming Throne doubled Shadow
  Puppeteers' ward {2} when bent cast Lethal Scheme (two ward triggers), which
  was fine rules-wise but another prompt-chain that ended in the spell being
  countered.
- Play-quality note: declining every Dragon trigger is also wrong — the 2/2
  tokens, Alela, Bandit, and Blackguard would all become 4/4s (plus
  counters). Declining only makes sense for Shadow Puppeteers itself. Hard to
  see that when you are answering the same yes/no prompt 20 times.

### Proposal

1. **Bulk-answer identical optional triggers.** When one event creates N
   copies of the same optional trigger for the same seat (same source + same
   effect), prompt once with options like `accept all`, `decline all`,
   `decide each`. Persist the choice for that trigger batch only. This is the
   key fix; everything else is secondary.
2. **Collapse the repeated prompt in the journal.** Do not require or record a
   thought for duplicate optional-trigger resolutions in the same batch, or
   journal a single batch summary ("Declined 19 Dragon triggers; accepted 1")
   instead of 20 lines.
3. **Don't wake non-active seats per trigger copy.** While a batch of triggers
   controlled by the active player is resolving on an otherwise empty stack,
   non-active seats can pass once for the whole batch instead of once per
   copy. (Related to the pass-priority proposals in §2.)
4. **Optional trigger auto-resolution for no-op answers.** If the trigger's
   effect would not change the board state (e.g. transforming an already-4/4
   creature, or a "may" with no legal/meaningful effect), auto-decline without
   waking the seat. Careful: do not auto-decline genuine buffs like the
   Dragon transformation on 1/1 tokens.

### Acceptance criteria

- A single attack that creates 20 identical optional triggers is answered in
  one prompt (or at most one per creature if the agent picks `decide each`),
  not 20 round-trips.
- No duplicated journal entries for a bulk-answered trigger batch.
- Non-active seats are not woken once per trigger copy when the active player
  is resolving their own triggers on an empty stack.

## 6. `pass_until` gets blamed for a blocker prompt that never existed

### Observation

- In the same combat (Round 8 Turn 3), megaz was eliminated at -1 by ten
  flying attackers. His final thought (thought 39) says: "I used pass_until
  next_stack_change; the game moved to declare blockers but no blockers prompt
  was ever delivered to me."
- That diagnosis is wrong (see
  `bug-eliminated-seat-prompted-for-discards.md`): every attacker had flying,
  megaz had zero legal blockers (Mothdust Changeling had been sacrificed; the
  7/7 Universal Automaton has changeling, not flying), so
  `auto_blockers_choice` (`decision.rs:137-140`) correctly auto-declared no
  blockers. His `PassUntil` at seq 1220 was submitted at 05:32:33.581Z, after
  blockers auto-resolved at 05:32:26.797Z.
- The confusion is understandable from the seat's point of view:
    1. The agent planned "block with the 7/7", then saw no blockers prompt and
       assumed a prompt was skipped by its `pass_until`.
    2. `PassUntil::NextStackChange` does not expire on phase/step changes while
       the stack is empty (`auto_pass_expired`, `engine.rs:679-698`), so an
       agent that just issued it sees a quiet stretch of priority windows and
       can easily attribute anything missing to it.
    3. Nothing in the seat update stream told him "declare blockers resolved
       with no legal blocks" — the next prompt was an Oona's Blackguard
       discard prompt after combat damage.

### Proposal

1. **Make the contract explicit in the prompts.** State in
   `seat-agent-prompt.md` / `server-instructions.md` that `pass_until` only
   auto-passes _priority_ windows; it never skips mandatory attacker/blocker,
   target, discard, or other pending decisions, which still arrive as pending
   actions when legal choices exist.
2. **Tell the seat when a mandatory declaration was auto-resolved.** When
   `auto_attackers_choice` / `auto_blockers_choice` resolves with no legal
   choices, surface that fact to the affected seat (pending/batch note or
   seat-visible history entry: "Declare blockers: no legal blocks; resolved
   automatically"). That closes the explanatory gap that led to the wrong
   post-mortem.
3. **Clarify `next_stack_change` semantics.** Document in the tool
   description that `pass_until: next_stack_change` lasts until a stack object
   appears _or the turn ends_, even across steps; or rename it (`until_stack_
change_or_turn_end`) if that behavior is surprising. Optionally include
   "auto-pass active until …" in `get_game_actions` / pending views so the
   seat knows why it was not woken.
4. **Do not require thoughts for repeated post-elimination prompts.** While
   the eliminated-seat bug is fixed, suppress journaling for a seat that has
   already lost, or journal one final summary only.

### Acceptance criteria

- A seat that passed with `pass_until` still receives attacker/blocker/target
  decisions whenever legal choices exist; prompts/docs say so explicitly.
- When declare blockers has no legal blocks, the seat-visible history or
  pending update records that it auto-resolved with no legal blockers.
- `pass_until` tool docs match actual expiry behavior.
