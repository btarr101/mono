# Moving agent-prompt mechanics into the MCP server

Status: proposal / implementation brief
Scope: `agent-knights-mcp` adapter, with supporting changes in `agent-knights-game`,
`agent-knights-core` (DTOs/tokens), `agent-knights-thoughts`, and `agent-knights-mtg`
(`decision.rs`).

## Problem

Seats in a live game are driven by subagents that receive a long prompt telling them
how to use the MCP tools. Today that prompt mixes two very different kinds of
instruction:

1. **Protocol plumbing** — the update/submit loop, mana-payment stepping, payload
   shapes for every action kind, token/game-id handling, greetings, message priority.
2. **Play policy** — e.g. "pick the first legal target", "attack with every creature",
   "blockers: []", "choose first of play_land, cast_spell, pass_priority".

The plumbing makes the prompt long and error-prone, and the hard-coded play policy
made the agents play badly (bouncing their own permanent with Regress, putting
beneficial auras on opponents' creatures, never blocking with a 0/4 wall, casting
X=0 pump spells, attacking for 0). The play policy is not part of the engine and does
not belong in the server either (see `docs/history/agent-knights-arch.md`: there is no
built-in policy controller).

Goal: move as much of the **protocol plumbing** as possible into the MCP server so
the seat prompt only has to say: play to win, use your judgment, evaluate the legal
choices offered, and journal your reasoning.

The worst offender is the old "Action policy by choices.kind" block in the prompt:

```text
4. Action policy by choices.kind:
   - priority: choose first of play_land, cast_spell, pass_priority. Use {"action_index": index}.
   - mana_payment: if !payable -> cancel; else if mana_ability_steps non-empty -> activate first step ...; else confirm.
   - attackers: attack with every option with non-empty valid_targets, first target each; empty if none.
   - blockers: [].
   - targets: per requirement pick first min_targets from legal_targets ...
   - objects: first min candidates' object_id ...
   - options: first min indices ...
   - order/boolean/number/text/colors/counters/partition/proliferate/distribution ...
```

Two separate things are wrong here:

- The **choice policy** half ("first", "every", `[]`, min values) is a bad play
  script and should simply be deleted, not moved anywhere.
- The **payload format** half (how to shape each `choices.kind` submission, the
  mana-payment steps) is tool API documentation. It belongs in the
  `submit_game_action` MCP tool description / schema docs and in the pending action
  view (Appendix E), not in the orchestrator's seat prompt.

## Non-goals

- No built-in policy controller or heuristic AI in the engine/server. Choosing the
  best play, targets, attackers, blockers, X values, etc. stays with the agent.
- No change to what is hidden from whom (`public` / `seat` / `full` views).

## Reference: what the seat prompt contains

See [Appendix A](#appendix-a-current-example-seat-prompt) for the current prompt
being used to run seats (the one with the rigid "first legal" action policy) and
[Appendix B](#appendix-b-improved-seat-prompt-before-server-changes) for the improved
prompt that removes the play policy and focuses the journal on reasoning. Appendix C
shows what the prompt can shrink to once the server-side changes below are in.
[Appendix E](#appendix-e-submit_game_action-tool-call-documentation) is the payload-
shape reference that should move into the `submit_game_action` MCP tool description
(not stay in the prompt).

## Proposed server-side changes

Each item lists the behavior, the affected surface, and notes. Suggested
implementation order is at the end.

### 1. Derive `game_id` and seat from the seat token

Every seat tool currently requires `game_id` plus `seat_token`
(`agent-knights-mcp/src/dto/requests.rs`, `src/server.rs`). The JWT already carries
both `game_id` and `seat` (`agent-knights-core/src/tokens.rs`, `TokenClaims`).

- Make `game_id` optional on seat-token tools (`get_game_updates`,
  `get_game_actions`, `submit_game_action`, `send_game_message`,
  `pass_game_message_priority`, and `record_thought`/`get_thoughts` do not take it
  currently but could accept it optionally).
- When `game_id` is provided, keep the existing verification behavior
  (`verify_seat_for_game`); when omitted, resolve it from the verified token.
- `game_id` in the response stays as today.

This removes one duplicated value and a class of "wrong game id" errors from every
seat prompt.

### 2. Attach a thought to `submit_game_action`

Journaling is currently a separate requirement enforced only by prompt wording;
agents can (and did) skip it.

- Add optional `thought: Option<String>` to `SubmitGameActionRequest`.
- When present, record it to the seat's journal in the same call/transaction as the
  action submission.
- Treat "significant" as: every pending action kind **except** `ManaPayment`, and
  **except** `Priority` submissions whose chosen action is `pass_priority`. For
  significant submissions, require `thought` (return a clear MCP error if absent, or
  record-and-warn if you prefer a softer rollout; prefer hard error once tests pass).
- Optionally include a `significant: bool` hint on `PendingGameActionDto` so agents
  can see why a thought is expected.
- Keep `record_thought` for notes that are not tied to an action (start of game, board
  changes on opponents' turns, mid-game refresh, final summary).

Result: "record a thought every time something significant happens" becomes
mechanically enforced instead of prompt-only.

### 3. Auto-pay mana

The prompt currently walks the agent through every mana tap:

> if `!payable` → cancel; else if `mana_ability_steps` non-empty → activate first
> step; else confirm.

`GameActionChoices::ManaPayment` already carries the payment plan (`plan_id`,
`request_hash`, `payable`, `life_to_pay`, `mana_ability_steps`, `warnings`).

- Accept a new `ManaPaymentAction::Auto` (or `{"kind":"mana_payment","action":"auto"}`)
  that walks the plan's mana-ability steps and confirms, returning the normal
  submission outcome.
- Only surface a mana-payment prompt when there is a real choice to make
  (e.g. multiple payable plans, life payment, color choice). If there is exactly one
  way to pay, auto-activate it server-side without waking the seat, or at least let
  the agent answer with the single `auto` action.
- Keep `confirm` / `cancel` / `activate` for advanced use and for tests.

Caveat: auto-pay removes source/color/life choices. For the current simple pools
(snow basics + Diamonds) that is harmless; gate auto-pay on the plan being
unambiguous or keep an override.

### 4. Surface pending actions and state through updates (fewer round-trips)

`UpdateEvent::GameActionPending` already carries the full pending action
(`agent-knights-game/src/game.rs` `accept_decision`, DTO in
`agent-knights-mcp/src/dto/responses.rs`). Agents still make a separate
`get_game_actions` call and a separate initial `get_game_state` call.

- Ensure the pending action in the update batch is enough to submit directly
  (it currently is); update tool descriptions accordingly.
- Optional convenience: add a combined `wait_for_action`-style tool (or enrich the
  update bootstrap) that long-polls the update stream and returns the pending action
  plus the seat's current state view in one response.
- Optional: include the seat state view in the bootstrap batch from
  `subscribe_updates` (cursor omitted) so the initial `get_game_state` call is not
  required for the first decision.

### 5. Index-based / template-based submissions + tool-call docs

The prompt spends a lot of text explaining payload shapes for every `choices.kind`.
That is MCP tool API documentation and must live in the server/tool layer, not in the
seat prompt:

- Document every `GameActionPayloadRequest` variant in the `submit_game_action` MCP
  tool description (and/or the schema doc comments on the request enum in
  `agent-knights-mcp/src/dto/requests.rs`). Appendix E has the reference text to move
  there. Also mention the mana-payment flow there (or make it `auto`, see #3).
- Emit a ready-to-fill `submission_template` on each `PendingGameActionDto` showing
  the exact JSON shape for the current `choices.kind` (with placeholders for indices,
  ids, counts), plus a short `next_step` hint.
- Optionally add a flat submission mode/tool (e.g. `submit_choice`) that takes
  indices into the view's lists instead of the nested core payloads:
    - targets: indices into `requirements[i].legal_targets` (or a `legal_target_sets`
      index);
    - attackers: option index + target index (or empty);
    - blockers: attacker option index + blocker index (or empty);
    - objects/options: indices into `candidates`/`options`;
    - distribution/counters/colors: simple arrays of numbers/colors.
      Map these to the existing `GameActionPayload` variants.

Doing this lets the prompt stop enumerating formats entirely and rely on the tool
description/pending action view.

### 6. Auto-pass pass-only priority windows

When `choices.kind == Priority` and the offered actions contain only
`pass_priority`, the server can submit the pass without creating a seat-facing pending
action / update event.

- Apply only when the list is genuinely pass-only; never auto-pass when any real
  action is offered.
- Decide whether this hides useful "priority happened" info; if so, still record the
  history event, just don't wake the seat.

This removes no-op wakeups and the temptation to "cast because it was offered".

### 7. Message rounds and greetings

Current prompt: send a greeting on first opportunity, then pass message priority
whenever it is your turn in a message round.

- Allow `create_game` to accept optional per-seat greeting text (or a generic
  greetings map) and send it automatically when the first message round opens.
- Auto-pass message priority for seats that do not want to speak (or make rounds
  opt-in for non-participating seats), so agents are not woken just to pass.
- If a round still needs the agent, include the round state in the update event as
  today.

### 8. Terminal state and final report support

- `get_game_updates` already returns `metadata`/`status`; make sure terminal status
  and outcome are on the batch/terminal response so the loop can stop without an
  extra state call.
- The final report itself stays orchestrator-side. Optionally add a small
  `get_game_summary`-style read (public history + seat thoughts counts) if useful;
  not required for the first pass.

### 9. Server-owned "how to play" instructions

All tool-usage/protocol instructions (the update loop, how to submit each choice
kind, `thought` on significant submissions, mana auto-pay, message rounds, stop
condition) belong to the MCP server, not the seat prompt.

- Expand the server `instructions` string in
  `agent-knights-mcp/src/server.rs` (`#[tool_handler(... instructions = "...")]`,
  currently one generic sentence) to be the authoritative "how to play" guide that
  MCP clients expose to agents at connect time.
- Keep each tool description self-contained and actionable (when to call it, what
  it returns, whether `thought` is required, that `game_id` is derived from the
  token, etc.).
- Include the current-state snapshot, `submission_template`, and a short
  `next_step`/hint on each `PendingGameActionDto` so the agent sees exactly how to
  act at the moment it matters.
- Do not duplicate this protocol text in the orchestrator's per-seat prompt; the
  prompt only passes identity, token, and the player's goals/journal expectations.

### 10. Bind the seat token to the MCP server process, not the prompt

The seat JWT is currently pasted into the prompt and repeated in every tool call
(`seat_token: ...`). It is long and opaque, so agents copy it wrong, and it ends up
pasted into thoughts/messages/journal history.

Preferred fix: configure the token on the MCP server connection, not in the prompt.

- Add `--seat-token` / `AGENT_KNIGHTS_SEAT_TOKEN` (and optionally
  `AGENT_KNIGHTS_TOKEN` for spectator/admin) to the simulator server args
  (`bins/agent-knights-simulator/src/main.rs`). The server verifies it once at
  startup, derives `game_id` + `seat` from the claims, and binds the process to that
  seat.
- Seat tools (`get_game_state`, `get_game_updates`, `get_game_actions`,
  `submit_game_action`, `record_thought`, `get_thoughts`, `send_game_message`,
  `pass_game_message_priority`) use the bound token internally. Make `seat_token`
  optional on those request DTOs (explicit arg still overrides, for tests and for
  shared-process/multi-role setups).
- The orchestrator configures each seat subagent's MCP server with its token in
  env/config. The token never appears in the prompt and the agent never copies it
  between calls.
- If the host cannot configure MCP env per subagent and all agents share one
  connection/process, fall back to a short join flow: the orchestrator passes only
  `game_id` + seat number; the first call (`join_game`) returns/binds a short opaque
  handle (or binds the transport session if the transport has sessions). The handle
  is still a secret, so also add the redaction guard below.

Defense in depth, regardless of which flow is used:

- Reject or redact JWT-like strings and known token values in `record_thought`,
  `send_game_message`, and the `thought` field of `submit_game_action`, so a
  pasted token can never enter the journal/message history (spectator-visible).
- Never echo tokens in error messages/responses; keep `Debug` redaction as-is.

Tests:

- env/arg-bound seat works with `seat_token` omitted;
- explicit `seat_token` still works and a mismatched token is rejected;
- `record_thought`/`send_game_message` redact or reject a JWT-shaped string.

## Suggested first slice

1. #1 (token-derived `game_id`) — small, low risk, visible prompt savings.
2. #2 (`thought` on submit + significance rule) — enforces the journal requirement.
3. #3 (`mana_payment: auto`) — removes the multi-step mana-tap ceremony.
4. #6 (auto-pass pass-only priority) — removes a lot of wakeups.
5. #9 (server-owned how-to-play instructions) — moves the protocol text out of the
   orchestrator prompt into the MCP `instructions`/tool descriptions (start with the
   expanded text; finalize wording once the other slices land).
6. #10 (seat token bound to the MCP server process) — removes the token from the
   prompt and from every call, plus journal/message redaction guard.

Then #5 (index-based submissions), #4 (combined wait / bootstrap state), #7
(greetings/message rounds).

## Tests to update / add

Existing MCP and game tests to check:

- `agent-knights-simulator/tests/mcp_game_flow.rs`
- `agent-knights-simulator/tests/mcp_smoke.rs` (tool list assertions)
- `agent-knights-mcp/tests/p6_mcp.rs`
- `agent-knights-game/tests/p3_game.rs`
- `agent-knights-mtg/src/decision.rs` unit tests

Add coverage for:

- seat tools without `game_id` (derived from token) and mismatched-token rejection
  still works when `game_id` is supplied;
- `submit_game_action` rejects/records a thought correctly for significant vs.
  `mana_payment` / pass-only priority;
- `mana_payment` auto pays a simple plan and returns the resolved outcome;
- pass-only priority does not emit a pending action;
- update batch can drive a submission without `get_game_actions` (if #4 implemented);
- index-based payload mapping for each supported choice kind (if #5 implemented);
- server `instructions` and tool descriptions contain the how-to-play protocol
  (loop, `thought` requirement, auto-pay, stop condition).

## Target prompt after these changes

With the above implemented (including #9 and #10), the seat prompt is only:

- identity (seat, player, deck); no token, no game id;
- "play to win; use your own judgment; passing is valid";
- journal expectations (thinking notes for the spectator and your own memory);
- "follow the server's instructions and tool descriptions for how to follow the
  game and submit actions";
- final summary thought.

All "how to play" protocol text (update loop, payload shapes, mana stepping,
message rounds, game-id plumbing, pass-only windows, stop condition) lives in the
MCP server's `instructions` field, tool descriptions, and pending-action views (see
Appendix D for the server-side instructions text that replaces Appendix C's "How to
play" block). The seat credential is passed once to the MCP server process via env/
config and never appears in the prompt or tool calls.

## Open questions

- Should a missing thought on a significant action hard-fail or warn-and-record?
- Should auto-pay be always-on, or only when the payment plan is unambiguous?
- Auto-pass: should auto-passed priority still create history events / updates to the
  seat?
- Greetings: config on `create_game` vs. letting the orchestrator keep sending the
  first message itself.
- For #5, prefer a new tool (`submit_choice`) or extend `submit_game_action` with a
  flat variant? Extending keeps the tool list stable.

## Appendix A: current example seat prompt

This is the prompt shape that produced the examples in the Problem section (values
for one seat; token and game id redacted, other seats use their own values):

```text
You are playing seat 0 (player Alex, blue deck Caelorna) in a live 4-player Commander game via agent-knights MCP tools.

Game ID: <GAME_ID>
Seat: 0
Seat token: <SEAT_TOKEN>

Never share this token. Tools: get_game_state, get_game_updates, get_game_actions, submit_game_action, get_game_messages, send_game_message, pass_game_message_priority, record_thought, get_thoughts. Do not spawn subagents.

THOUGHT JOURNALING IS REQUIRED (this is your persistent private memory across turns and context compaction; opponents cannot read it, but spectator/admin history can). Keep each thought under ~40 words:
- Immediately after syncing, record a thought with your seat/color, opening hand shape, and initial plan.
- Before every pending decision where you take a real action (play_land, cast_spell, attackers, targets, mana payment for a cast), record a 1-2 sentence thought: what you are about to do and why. A plain pass_priority with no other useful action does not need one.
- When your turn ends or another player's action visibly changes the board, record one line of observation/next-step reminder.
- At game end, record a final summary thought.
- Once mid-game (after your first turn), call get_thoughts to verify the journal and refresh your memory.

Also:
1. Call get_game_state once at start.
2. On your first opportunity, send one message: send_game_message {game_id, seat_token, text: "Alex (blue) says hello."}; afterwards pass message priority whenever it is your turn in a message round.
3. Loop get_game_updates {game_id, seat_token, timeout_ms: 15000} with the cursor; call get_game_actions when an action may be pending; submit via submit_game_action {game_id, seat_token, action_id, action}.
4. Action policy by choices.kind:
   - priority: choose first of play_land, cast_spell, pass_priority. Use {"action_index": index}.
   - mana_payment: if !payable -> cancel; else if mana_ability_steps non-empty -> activate first step with {"kind":"mana_payment","action":"activate","source":step.source,"ability_index":step.ability_index}; else confirm.
   - attackers: attack with every option with non-empty valid_targets, first target each; empty if none.
   - blockers: [].
   - targets: per requirement pick first min_targets from legal_targets (or legal_target_sets[0] if empty), formatting as shown by the view.
   - objects: first min candidates' object_id (or [] if min 0).
   - options: first min indices (or []).
   - order: all items' object_id; boolean false; number min; text initial_value or ""; colors available_colors[0] repeated count; counters min_total to first available index; partition []; proliferate empty; distribution min_per_target across first targets, remainder to first.
5. Stop when get_game_state status != "running". Report: thoughts recorded (count/topics), get_thoughts verification, cards played/cast, attacks, messages, final status, errors.
```

Problem lines in that prompt map to observed misplays:

- `priority: choose first of play_land, cast_spell, pass_priority` → casting something
  the moment priority opens instead of passing or holding mana.
- `targets: pick first min_targets from legal_targets` → Regress bounced the caster's
  own Island; Monstrous Growth and Twisted Experiment both went onto the opponent's
  Steel Wall.
- `attackers: attack with every option ... first target each` → Caelorna (0 power)
  attacked; 1/1s spread damage across seats.
- `blockers: []` → 0/4 Steel Wall never blocked a 1/1 attacker for free.
- `number min` → Enrage cast for X=0.

## Appendix B: improved seat prompt (before server changes)

Drop-in replacement for the per-seat prompt that drops the play-policy script and
focuses the journal on reasoning. Template values are filled per seat:

| Seat | `{{SEAT}}` | `{{PLAYER_NAME}}` | `{{COLOR}}` | `{{DECK_NAME}}` | `{{GREETING}}`                        |
| ---- | ---------- | ----------------- | ----------- | --------------- | ------------------------------------- |
| 0    | 0          | Alex              | blue        | Caelorna        | Alex (blue) says hello.               |
| 1    | 1          | Blake             | black       | Ihsan           | Blake (black) is in.                  |
| 2    | 2          | Casey             | red         | Rorix           | Casey (red) is ready to rumble.       |
| 3    | 3          | Drew              | green       | Terrian         | Drew (green) wants big stompy things. |

```text
You are playing seat {{SEAT}} ({{PLAYER_NAME}}, {{COLOR}} deck {{DECK_NAME}}) in a live 4-player Commander game via agent-knights MCP tools.

Game ID: {{GAME_ID}}
Seat: {{SEAT}}
Seat token: {{SEAT_TOKEN}}

Never share this token.

Tools: get_game_state, get_game_updates, get_game_actions, submit_game_action,
get_game_messages, send_game_message, pass_game_message_priority, record_thought,
get_thoughts. Do not spawn subagents.

You are here to play Commander — play to win. Use your own judgment based on your
hand, the board, life totals, and your goal. Consider all the legal choices you're
offered and pick the one you think is best; don't assume the first listed option is
best, and remember that passing is a real choice when that's the right call.

THOUGHT JOURNAL (required — this is your private memory across turns, and it is
also the record of your thought process for the spectator watching the game):
- Record a thought EVERY TIME something significant happens. Never stay silent
  through a significant moment or decision.
- Significant means: your land drop; any cast/activation or deliberate pass;
  target, attacker, blocker, X-value, or mode choices; and any opponent action
  that changes the board, life totals, or your plan. Routine mana-tap steps are
  not significant and need no note.
- Opponents cannot read the journal, but the game's spectator/admin can. Write real
  notes on what you're thinking and why, not a narration of which button you clicked.
- Keep each thought short, under ~40 words, and useful to your future self after
  context compaction.
- At sync: note your seat/color, hand shape, and initial plan.
- Before each decision: note what you're about to do, why, and any alternative you
  considered and rejected.
- When your turn ends or another player visibly changes the board: note what
  changed and what you plan to do about it.
- Once mid-game (after your first turn), call get_thoughts to review your journal
  and refresh your memory.
- At game end, record a final summary thought: what you did, what worked, what
  you'd do differently.

Setup and messaging:
1. Call get_game_state once at start.
2. On your first opportunity, send one message:
   send_game_message {game_id, seat_token, text: "{{GREETING}}"}
   Afterwards, pass message priority whenever it is your turn in a message round.
3. Loop get_game_updates {game_id, seat_token, timeout_ms: 15000} with the cursor.
   When an action may be pending, call get_game_actions (and get_game_state if you
   need the board state) and submit via submit_game_action {game_id, seat_token,
   action_id, action}.

Follow the submit_game_action MCP tool description and the pending action view for
the payload shape of the current choices.kind (including mana payment steps).

Stop when get_game_state status != "running". Report: thoughts recorded (count and
topics), get_thoughts verification, cards played/cast, attacks and blocks, messages,
final status, and any errors.
```

## Appendix C: target seat prompt after server changes

This is the full paste-ready per-seat prompt once the server-side items above are
implemented (at least #1, #2, #3, #5, #6, #7, #9, #10). It assumes the MCP server
exposes the how-to-play protocol through its `instructions`, tool descriptions, and
pending action views (see Appendix D), the seat token is bound to the MCP server
process rather than the prompt (#10), `game_id` is derived from the seat token,
submissions carry `thought` and use view indices/templates, mana is auto-paid,
pass-only priority and idle message rounds are handled server-side, and the pending
action view carries the current state and a submission template. Notice there is no
"how to play" block and no token in this prompt — both live in the MCP server.

```text
You are playing seat {{SEAT}} ({{PLAYER_NAME}}, {{COLOR}} deck {{DECK_NAME}}) in a live 4-player Commander game via the agent-knights MCP tools.

Your MCP server connection is already authenticated as this seat. Do not spawn
subagents.

Play to win. Use your own judgment based on your hand, the board, life totals, and
your goal. The pending action view lists every legal choice; evaluate them and pick
the one you think is best. Don't assume the first option is best, and passing is a
real choice when that is the right call.

THOUGHT JOURNAL (required — this is your private memory across turns, and the
spectator watching the game reads it to follow your reasoning):
- Record a thought EVERY TIME something significant happens; never stay silent
  through a significant decision or moment.
- Significant means: your land drop; any cast/activation or deliberate pass;
  target, attacker, blocker, X-value, or mode choices; and any opponent action that
  changes the board, life totals, or your plan. Routine mana taps and pass-only
  priority windows are handled by the server and need no note.
- Opponents cannot read the journal, but the spectator/admin can. Write what you are
  thinking and why, not a narration of what you clicked.
- Keep each thought short, under ~40 words, and useful to your future self after
  context compaction.
- Submitting a significant action requires a `thought`; that note is your journal
  entry for the decision. Include what you are doing, why, and any alternative you
  considered and rejected.
- Use record_thought for everything else: at start (seat/color, hand shape, initial
  plan), when another player changes the board (what changed, your next step), once
  mid-game to review get_thoughts, and at game end (final summary: what you did,
  what worked, what you'd do differently).

Follow the game using the agent-knights MCP server's instructions and tool
descriptions. When you finish, write your final summary thought with record_thought.
```

If only the first slice (#1, #2, #3, #6) is implemented, the payload formats and
mana-payment instructions should already be in the MCP tool description (Appendix E),
not copied back into the prompt; message-round handling can stay a one-line note
until #7 lands.

## Appendix D: server-side "how to play" instructions

This is the content that moves out of the seat prompt and into the MCP server
(`instructions` on `#[tool_handler(...)]` in `agent-knights-mcp/src/server.rs`, plus
repeated/shortened in tool descriptions and pending-action hints):

```text
You are a seat in a live Commander game. Your MCP server connection is bound to your
game and seat; tool calls do not need a game_id or seat_token. Do not spawn
subagents.

The game is driven by pending actions:
1. Call get_game_state once to see your hand, the board, and life totals.
2. Long-poll get_game_updates with the returned cursor (timeout_ms: 15000). Status
   and outcome are on every batch; stop when status != "running".
3. Pending actions arrive with the seat's current state and a submission_template
   for the current choices.kind. Choose an action, then submit it with
   submit_game_action {action_id, action, thought}.
4. Submissions for significant decisions must include `thought` (your journal entry
   for that decision, under ~40 words). Mana payment steps and pass-only priority
   prompts are not significant and need no thought.
5. Mana is auto-paid when payment is unambiguous. If a mana_payment prompt still
   appears, it is a real choice (e.g. color or life); make it.
6. Message rounds: use send_game_message to talk when a round is open; idle seats
   pass automatically. Greetings are sent automatically if configured.
7. record_thought stores notes that are not tied to an action (game start, board
   changes on opponents' turns, mid-game review via get_thoughts, final summary).
```

## Appendix E: `submit_game_action` tool-call documentation

This is the payload-shape reference currently stuffed into the seat prompt's old
"Action policy by choices.kind" block (minus the bad "first/every/[]" play policy,
which should just be deleted). It belongs in the MCP tool description for
`submit_game_action` (and/or doc comments on `GameActionPayloadTaggedRequest` in
`agent-knights-mcp/src/dto/requests.rs`), with `submission_template` on the pending
action view showing the current one. Do not include play advice like "pick the first
legal target" here — only the API shape.

```text
submit_game_action {action_id, action, thought?}

Submit the action payload matching the pending action's choices.kind. `thought` is
required for significant submissions (anything except mana_payment steps and
pass_priority) and is recorded in your journal.

Payload shapes (`action`):
- priority: {"action_index": <index into choices.actions>} or
  {"kind":"priority","action_index":<index>}. Pick the action you want, including
  pass_priority.
- mana_payment: {"kind":"mana_payment","action":"confirm"|"cancel"|"activate",
  "source":<object_id>,"ability_index":<index>}. For activate, use the
  mana_ability_steps entry's source and ability_index. If !payable, cancel; if steps
  remain, activate the next step; when no steps remain, confirm. (After #3: prefer
  {"kind":"mana_payment","action":"auto"}.)
- attackers: {"kind":"attackers","attackers":[{"creature":<object_id>,
  "target":{"kind":"player","seat":<n>}}]} — target may also be
  {"kind":"planeswalker","object_id":<id>} or {"kind":"battle","object_id":<id>}.
  Empty attackers list to attack with nothing.
- blockers: {"kind":"blockers","blockers":[{"blocker":<object_id>,
  "attacker":<object_id>}]}. Empty list for no blocks.
- targets: {"kind":"targets","targets":[{"kind":"player","seat":<n>} |
  {"kind":"object","object_id":<id>}]} — satisfy each requirement's min_targets/
  max_targets from its legal_targets (or legal_target_sets).
- objects: {"kind":"objects","object_ids":[<id>...]} — choose from candidates,
  respecting min/max.
- options: {"kind":"options","indices":[<index>...]} — choose from options,
  respecting min/max.
- order: {"kind":"order","object_ids":[<id>...]} (all items, in order) when
  supported by the view/payload.
- boolean: {"kind":"boolean","value": true|false}.
- number: {"kind":"number","value":<u32>} (e.g. an X value; pick the value you
  want, within min/max).
- text: {"kind":"text","text":"<string>"}.
- colors: {"kind":"colors","colors":["<color>"...]} — count from choices.count,
  respecting same_color/distinct_colors and available_colors.
- counters: {"kind":"counters","counters":[{"index":<n>,"count":<n>}...]}
  totaling at least min_total and at most max_total.
- partition: {"kind":"partition","object_ids":[<id>...]} (see partition view).
- proliferate: {"kind":"proliferate","permanents":[<id>...],
  "players":[<seat>...]}.
- distribution: {"kind":"distribution","distribution":[{"target":{...},
  "amount":<u32>}...]}, total = choices.total, each at least min_per_target.

See the pending action view for the concrete ids/indices available right now.
```
