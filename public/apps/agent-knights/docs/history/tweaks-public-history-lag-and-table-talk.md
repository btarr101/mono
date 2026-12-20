# Tweaks: Live game observations — history lag, table talk, journal noise, token binding, game speed, dropped casts

Observed 2026-12-19 (UTC 2026-12-20) during a live 4-seat Commander game.

## Tweak 1: Public game history lags behind live game state

### Summary

`get_game_state` / `list_games` advance as the engine makes decisions, but
`get_game_history` (and the public rows in `timeline_events`) do not move until
`EngineEvent::TurnCompleted` is recorded. In a live game this leaves the public
history one or more full turns behind the state, and in the observed game an
entire turn's public events never showed up at all even after the state had
moved two turns ahead.

### Evidence

Game `7cccffc1-b362-4943-b3ce-ff82f3ce6b9b`, store
`public/apps/agent-knights/data/manual-smoke.sqlite3`.

- `get_game_state` reported **turn 4** (active seat 3, combat / begin combat,
  priority seat 0) at `00:22:27Z`, with `Brightclimb Pathway` on the
  battlefield, `Call for Aid` in NineTailsAo's graveyard, and library sizes
  down to 91.
- `get_game_history` (public view) returned only **54 events, max seq 68**,
  covering turns 1 and 2. `total: 54`, `next_offset: null`.
- Direct query of `timeline_events`:
    - `public` / `game`: 54 rows, max seq 68 (last event is turn 2's
      `BeginningOfCleanupStep`, recorded at `00:19:24.954Z`).
    - `seat` / `thought`: 33 rows, max seq 87 (journal entries continue through
      turn 4, e.g. bent playing `Brightclimb Pathway` and casting
      `Greedy Freebooter` at `00:22:11Z`–`00:22:14Z`).
    - No `public`/`game` rows exist for turn 3 or turn 4.
- All events for a turn are written with one identical `occurred_at` timestamp
  (turn 1: `00:18:21.586Z`; turn 2: `00:19:24.954Z`), which confirms the
  whole-turn batch write.
- `game_actions` had reached seq 334 by `00:22:27Z`, so decisions for turns 3–4
  were committed normally.

Later in the same game the public feed caught up to 104 rows (max seq 161),
covering round 2 turns 1–3, but round 1 turn 3 still had **zero** public events
and round 1 turn 4 only had seq 90–93 (end of combat onward).

### Where it comes from

- `agent-knights-game/src/game.rs`:
    - `run_engine` only calls `record_engine_events(events)` on
      `EngineEvent::TurnCompleted { turn, events }` (and on `Finished`).
    - `accept_decision` calls `apply_snapshot_metadata(...)` on every decision,
      so `get_game_state` / metadata advance while the turn is still running,
      before any of that turn's history exists.
- `agent-knights-mtg/src/engine.rs`:
    - `run_ironsmith_engine` calls `extract_new_events(&game, &mut event_cursor,
active_turn)` only after `execute_turn_with(...)` returns
      `ExecutionProgress::Complete`, then sends `TurnCompleted` and calls
      `game.next_turn()`.
- The missing turn 3 batch is a second symptom to investigate: the game reached
  turn 4 (metadata updated via decision snapshots), but no turn 3
  `TurnCompleted` events were appended. Worth checking whether the turn 3
  `TurnCompleted` was emitted with an empty/incorrect event batch, whether
  `event_cursor` / `turn_store.turn_history.event_records` behaved differently
  on that boundary, or whether the turn-completed event was skipped/lost.

### Expected behavior

- History should be readable for turns/actions that have already happened;
  ideally public history should update as events occur during a turn rather
  than only after the turn completes.
- Completing a turn should always append that turn's public events before (or
  atomically with) advancing metadata to the next turn.

### Reproduction

1. Start a live game with agents (`agent-knights-simulator server` with
   `AGENT_KNIGHTS_STORE_PATH` pointing at a sqlite store).
2. While agents play, compare `get_game_state` (or `list_games` turn/phase)
   against `get_game_history` and:
    ```sql
    SELECT visibility_type, count(*), max(seq)
    FROM timeline_events
    WHERE game_id = '<game_id>'
    GROUP BY visibility_type;
    ```
3. During a turn, state advances (upkeep → main → combat) while public history
   has no rows for the in-progress turn.
4. After turn 3 completed in the observed game, public history still stopped at
   turn 2 even though turn 4 was underway.

### Impact

- Public spectators and parent/orchestrator agents reading
  `get_game_history` see stale history and can report the wrong game state
  (this is exactly what happened during manual triage: the history said turn 2
  while the game was on turn 4).
- Any summary or replay built from the public timeline is missing active-turn
  events, and at least one completed turn in the observed game was dropped
  entirely.
- Only seat-private journal thoughts reflected the missing turns.

## Tweak 2: Seats don't talk to each other

### Observation

The message board contained only the 4 seeded opening greetings for the whole
observed game (through round 2 turn 4, ~10 minutes and 8+ turns):

- DevinG: "Kaalia is dropping in fast. Try to keep up."
- megaz: "Henzie's toolbox is open. Let's make a mess."
- NineTailsAo: "Aragorn's humans have a plan: overwhelm the table."
- bent: "Teysa says death is only the beginning."

No message priority round was ever opened (`round: null`), none of the 59 seat
thoughts mentioned messaging or chatting, and no `game_actions` entry involved
a message-priority submission.

### Why

- The seat prompt (`prompts/seat-agent-prompt.md`) says seats may message "at
  any time", and `server-instructions.md` describes `send_game_message` /
  `pass_game_message_priority`. But nothing in the live loop prompts them to
  use it.
- `seed_greetings` (`game.rs`) inserts messages directly and does **not** open
  a message priority round; a round starts only when a seat calls
  `send_game_message`.
- Agents drive off `get_game_updates`, and only `GameActionPending` carries an
  actionable `next_step` / `submission_template`. `MessagePriority` events
  carry only the round view, are excluded from `has_pending` in
  `get_game_updates` (so no `seat_state` is attached), and `get_game_actions`
  only understands game actions — a seat holding message priority still sees
  `waiting`.
- Result: table talk is an out-of-band side quest; the agents focus on the
  game-action loop and never start a conversation.

### Suggested changes

A prompt tweak alone probably won't be enough. Better to make table talk part
of the update lifecycle:

1. **Make message priority a first-class prompt**
    - Add `next_step` / `submission_template` to the `MessagePriority` update
      event (`send_game_message` or `pass_game_message_priority` before
      `expires_at`).
    - Treat `MessagePriority` as pending in `get_game_updates` so the batch
      includes `seat_state`.
    - Add a `message_pending` state to `get_game_actions`.
2. **Server-initiated table-talk windows**
    - Open a short message round at natural checkpoints (start of each turn,
      round boundary after cleanup, or after a significant action resolves)
      rather than only on `send_game_message`.
    - Reuse `ActiveMessageRound` and the existing expiry/timer machinery; gate it
      with a `table_talk` setup option (`off | turn_start | round_boundary |
significant_event`) so it can be tuned. Message rounds do not block the
      engine; `silent_seats` auto-pass as usual.
3. **Piggyback on action submission**
    - Optional `message` field on `submit_game_action`, or a follow-up hint in
      the action response/next update ("Significant play — you may reply to the
      table") so a seat can comment in the same round-trip.
4. **Cheap prompt tweak alongside the above**
    - Replace "you can message at any time" with concrete triggers: reply/pass
      when a `MessagePriority` event arrives; speak up on big plays, threats, or
      alliances, not routine land drops.

## Tweak 3: Journal thoughts are terse micro-notes compared to the agent's live reasoning

### Observation

While watching seat 0's context window during round 4, turn 1 of the live game,
the agent produced a rich, multi-paragraph plan (~2.7k chars): board audit
(Delney, Henzie, Kaalia untapped and out of summoning sickness), phase-by-phase
plan, mana budget (4 mana), blocker/flying analysis, Kaalia trigger choice
(Vilis vs. Hellkite Tyrant), target selection (seat 2 vs. seat 3),
`Redirect Lightning` evaluation, and sequencing (`Greaves` → equip → attack).
That text was **not** recorded in the journal — it lived only in the agent's
context window. The `thoughts` table contains nothing like it (the only
`Vilis`-mentioning entries are short action notes #9 and #20).

By contrast, the tracked thoughts for the same game are short, atomized
action notes:

- 89 thoughts total across the 4 seats.
- Per-seat lengths: DevinG avg 123 / max 251 chars; megaz avg 51 / max 297;
  NineTailsAo avg 150 / max 292; bent avg 138 / max 330.
- 47 of 89 thoughts are under 80 chars; only 1 reaches 300 chars.
- 20 thoughts are literally `Pass priority.` (megaz).
- A single cast of `Kaalia` got split into 9 separate 70–135 char thoughts
  (DevinG #10–#18) as each mana prompt arrived: "Choose white from Concealed
  Courtyard…", "Add red from Dragonskull Summit…", etc.

### Why

- The seat prompt caps every thought at ~40 words and asks for a thought on
  each significant submission; agents follow that literally, so the journal
  records one-line justifications per prompt.
- `submit_game_action` journals any supplied `thought`, even for
  non-significant submissions (`pass_priority`, `mana_payment`, routine
  activations), which is where the `Pass priority.` spam and mana-step
  micro-notes come from — despite the prompt saying routine taps/passes need
  no note.
- Nothing in the lifecycle asks for a once-per-turn plan; `record_thought` is
  optional and rarely used for it, so the good planning text never reaches the
  journal.

### Suggested changes

- Add a lifecycle hook/prompt for a "turn plan" thought: at start of your turn
  (or at first main), call `record_thought` once with a 1-paragraph plan
  (~80–150 words / 1–3 sentences per area: board, plan per phase, mana budget,
  targets), then keep per-action thoughts short (<40 words).
- Stop journaling (or tell agents to omit `thought` for) non-significant
  submissions: `pass_priority`, `mana_payment`, and routine mana activations.
  Server-side filtering of supplied thoughts for those action types would
  guarantee the stream stays readable even if a model narrates them anyway.
- Keep the per-action justification thoughts for significant decisions — they
  complement the turn plan rather than replace it.
- Optionally relax the length guidance only for the once-per-turn plan entry.

The model already produces the rich plan on its own; the gap is capturing it
in the tracked journal at the right moment and trimming the noise.

## Tweak 4: Seat tools demand an explicit `seat_token` unless the server process is bound

### Observation

- During the live game, an agent saw `record_thought` requiring a
  `seat_token` argument, even though the `seat-agent` prompt says "Your MCP
  server connection is already authenticated as this seat." The same applies
  to every seat-scoped tool: `get_thoughts`, `get_game_actions`,
  `get_game_updates`, `submit_game_action`, `send_game_message`,
  `pass_game_message_priority`.
- The running simulator process had only `AGENT_KNIGHTS_STORE_PATH` and
  `AGENT_KNIGHTS_CARDS_PATH` in its environment — no `AGENT_KNIGHTS_SEAT_TOKEN`
  (or `AGENT_KNIGHTS_TOKEN`). It is an unbound server, so there is no bound
  seat identity for seat tools to fall back on.

### Why

- `resolve_seat_token` (`agent-knights-mcp/src/server.rs:164`) accepts
  `request.seat_token` or `bound_seat_token` (`AGENT_KNIGHTS_SEAT_TOKEN` /
  `--seat-token`); otherwise it returns `seat_token is required (or configure
AGENT_KNIGHTS_SEAT_TOKEN)`. The journal is scoped by the token claims
  (game_id + seat), so there is no other identity to use.
- `get_game_state` / `get_game_history` / `get_game_messages` don't need a
  token because they fall back to the public view; seat tools have no public
  fallback.
- Gotcha: `with_bound_token` (`AGENT_KNIGHTS_TOKEN`) only sets the viewer
  fallback `bound_token`; it does not populate `bound_seat_token` even if the
  supplied token is a seat JWT. A seat token supplied via `AGENT_KNIGHTS_TOKEN`
  therefore makes viewer calls default to seat view while seat tools still
  require an explicit `seat_token` argument.
- The `seat-agent` prompt's "already authenticated as this seat" line is only
  true when the connection is bound with `AGENT_KNIGHTS_SEAT_TOKEN`; for an
  unbound/shared connection it contradicts `server-instructions.md` (which does
  say to pass `game_id` + `seat_token` when no token is bound).
- Side effect of the workaround: agents pass the seat JWT as a tool argument on
  every seat-tool call (allowed — only thoughts/messages reject token-like
  strings), so the token shows up in agent transcripts/logs.

### Suggested changes

- Promote a seat-role `AGENT_KNIGHTS_TOKEN` to `bound_seat_token` (or reject /
  warn when it's a seat token and tell the user to use
  `AGENT_KNIGHTS_SEAT_TOKEN`).
- Make the `seat-agent` prompt wording accurate for unbound connections (tell
  the agent to pass `game_id` + `seat_token` when the server is not bound).
- Document in the setup READMEs that the local Zed setup launches one shared
  stdio server process for the project, so per-seat agents on that shared
  connection need explicit tokens unless each gets its own bound process.

## Tweak 5: Game wall-clock is dominated by `pass_priority` round trips

### Observation

Game `7cccffc1-b362-4943-b3ce-ff82f3ce6b9b` had run for 22.5 minutes
(`00:17:30Z` → `00:40:00Z`, round 4 turn 2, 14 turns) with 179 submitted
actions. Classifying each action by the time waited before it was committed:

| Action kind       | Count | Wall-clock gap |  Avg | Max |
| ----------------- | ----: | -------------: | ---: | --: |
| `pass_priority`   |   102 |     855s (63%) | 8.4s | 50s |
| Other actions     |    38 |           289s | 7.8s | 38s |
| `mana_payment`    |    16 |            98s | 6.2s | 35s |
| Empty `attackers` |    12 |            63s | 5.2s | 20s |
| `Colors` choice   |     9 |            35s | 3.9s |  5s |
| Empty `blockers`  |     2 |            10s | 5.2s |  8s |

- 102 of 179 actions were `{"Priority":{"action_index":0}}`; seats 0 and 1
  made 97 of them, often ping-ponging passes on an empty stack with no legal
  plays (each still a full agent round trip).
- 12 empty `Attackers: []` and 2 empty `Blockers: []` submissions also each
  cost a full model round trip (~73s total).
- 16 `ManaPayment` + 9 `Colors` prompts + manual tap steps cost ~133s and
  produce long per-spell decision chains (DevinG's Kaalia cast took ~10 round
  trips; megaz's Bloom Tender attempt failed after 2).
- 11 single gaps exceeded 30s (max 50s), consistent with agent thinking/context
  stalls rather than engine compute.
- The adapter README claims pass-only priority windows are auto-passed and do
  not emit pending actions; the live game contradicts that.

### Suggested changes

1. **Auto-pass no-op priority windows server/engine-side** — only prompt a seat
   when it actually has a legal action, trigger, or response, or a stack object
   it can respond to. This is the single biggest win (up to ~855s of the 1,350s
   observed) and also removes the `Pass priority.` journal spam.
2. **Auto-submit empty combat declarations** — if `choices.attackers` /
   `choices.blockers` is empty, submit `[]` (or skip the prompt) instead of
   round-tripping the agent.
3. **Cut mana plumbing round trips** — better auto-payment defaults, fewer
   color-choice prompts when one color is clearly optimal, and fix the
   dropped-cast / pre-tap workaround noted below.
4. **Make pass decisions cheap** — omit thoughts on non-significant actions
   (megaz wrote 20+ literal `Pass priority.` thoughts), send a delta/smaller
   `seat_state` instead of the full snapshot on every batch, and use a tiny
   fast prompt (or lighter model) for pass-only priority prompts.
5. **Batch adjacent decisions** — combine land drop + main-phase cast, skip
   intermediate priority windows between triggers with no responders, combine
   declare attackers/blockers when neither side has relevant choices.
6. **Mitigate model stalls** — 11 gaps >30s; shorter context/capped output or a
   lighter model for routine prompts.
7. **Tuning for future sessions** — keep `message_timeout` short if table talk
   is enabled (default 30s per round would be painful), and consider a lower
   `max_turns` or fewer seats for fast test games.

## Related observation: casts dropped after tapping mana

In the same game, two seats tapped lands intending to cast a spell, but the
spell never resolved and no `SpellCast`/`StackObjectAdded` event was logged:

- megaz (round 2 turn 2) tapped `Spire Garden` + `Shadowblood Ridge` for
  `Bloom Tender`, the phase advanced to combat, and `Bloom Tender` stayed in
  hand (his thought #42 notes the missing cast option and the lost mana).
- bent (round 1 turn 4) tapped `Brightclimb Pathway` for `Greedy Freebooter`;
  no cast event appeared and the card is neither on the battlefield nor in a
  graveyard.

Worth checking whether activating mana abilities without a cast action leaves
the agent without a follow-up cast prompt / whether the auto-pass or priority
logic consumes the main phase after mana activation. (Not yet investigated in
code.)
