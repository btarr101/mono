# QA notes — personalities pod (`6ebc60d2-6922-49a2-98a4-4d9ed283449f`)

This file is self-contained: all findings below are supported by the data in
this folder (`transcript.md`, `game-actions.md`/`.csv`, `logs/timeline-events.jsonl`,
`logs/thoughts.md`, `logs/game.json`), unless explicitly marked as
agent-reported from live prompts or operator observations that are not part of
the exported event history.

## 1. Operational: mid-game seat-agent restart and recovery

**What happened**

- During the live game, Sentinel's seat agent (seat 2) connection dropped. All
  four seat agents were stopped and restarted at Round 6, turn 3 from the same
  game and existing `seat_handle` values. The restarted agents resumed at the
  pending Sentinel action and played through to the terminal state.
- The game itself remained healthy: terminal `status: finished`, winner seat 1
  (Broker), reason `last player remaining`, `error: null`. No invalid-action
  abort occurred.
- The restarted agents reported transient transport errors during play
  (`mcp-remote: fetch failed`, context-server request timeouts, and one WSL
  sleep failure) and all recovered by retrying.

**Assessment**

- The restart pattern worked: a dead seat agent can be replaced without
  recreating the game or losing state because seat handles remain valid for the
  running game.
- Still worth instrumenting seat-agent liveness so a dead seat is detected
  before a pending action hits its deadline, and so the parent can restart all
  seats automatically rather than waiting for a human to notice.

## 2. Critical API issue: `order` prompt payload is still broken as advertised

**What happened**

- Instigator T17 (`22:32:24Z`, seq 897): _"Order prompt rejected the order kind;
  retrying with objects in order."_
- Broker's final thought T73 (`00:17:53Z`) also lists: _"'order' payload
  rejected, 'objects' works"_. Sentinel's final thought T108 (`00:17:48Z`)
  repeats: _"order prompts require objects form."_
- The thoughts are full of trigger-ordering decisions (51 occurrences of
  "order" in `logs/thoughts.md`), including at seq 527, 557, 570, 599, 653, 678,
  679, 897, 960, 1012, 1023, 1127, 1177, 1467, 1513, etc.

**Assessment**

- This is the same `GameActionPayloadRequest` gap reported for earlier games:
  the `submission_template` advertises `{"kind":"order","object_ids":[...]}` but
  the payload is rejected; agents must discover the `{"kind":"objects",
"object_ids":[...]}` fallback. It is still present and directly wastes
  agent turns.
- Add the `order` variant or stop advertising it in `submission_template`; add
  a regression test for the advertised shape.

## 3. Message-window and table-talk issues

### 3.1 Eliminated seats still receive `message_priority` windows

- Warlord was eliminated at `23:24:03Z` (seq 1905); the Warlord seat's final
  report says `message_priority` events for the eliminated seat 0 still fired,
  each returning a very large full `seat_state`, and windows often expired
  before a reply could round-trip.
- Instigator was eliminated at `00:02:08Z` (seq 2730); Instigator's final report
  says table-talk `message_priority` windows were still assigned to it (and to
  eliminated seat 0) after elimination, including very short ~10s expiries.
- In the transcript, Warlord's last message is #268 at `23:24:01Z` (2 seconds
  before elimination) and Instigator's is #315 at `00:00:17Z` (before
  elimination); no eliminated seat successfully posted after death, but the
  prompt behavior is agent-reported.
- Keep voluntary post-death table talk optional if desired; remove eliminated
  seats from the required responder rotation.

### 3.2 Ten-second message windows are too tight and windows churn

- `message_timeout_ms` was 10000. Broker's final report: one message window
  expired while composing a reply. Sentinel's final report: message-priority
  windows expired quickly. Warlord's final report: windows often expired (~10s)
  before a reply could round-trip.
- The game produced **318 messages** — far more than prior archives (103–166).
  Round 8 alone has **146 messages** across `23:14:52Z`–`23:28:31Z`, a long
  personality-driven argument over the Warlord elimination and contract
  breach. 146 of 318 messages (46%) land in one round.
- Consider a longer default window or clear expiry feedback; avoid repeatedly
  re-opening talk rounds for the same table moment if a seat has just replied.

### 3.3 Huge seat-state payloads and terminal-status timing

- Broker's final thought T73: _"huge view echoes on every submit"_ and
  _"terminal status appeared while waiting after attackers were declared."_
- Warlord's final report: each `message_priority` event returned a very large
  full `seat_state` payload.
- Broker worked around it by polling `get_game_actions` for lightweight state.
  Consider trimming repeated full-state echoes on action/message responses and
  confirming when terminal status is surfaced relative to combat damage.

## 4. Rules/engine anomalies

### 4.1 Phelia, Exuberant Shepherd: attack exile target list not mana-value filtered

- Sentinel's final thought T108: _"Phelia's attack exile is not filtered by
  mana value"_. Sentinel T101 (`00:10:31Z`) planned Phelia's exile triggers and
  T108 says the target list included high-mana-value nonland permanents such as
  Shilgengar and Archangel of Tithes even though the card's text restricts the
  exile to permanents with mana value ≤ Phelia's power (2).
- Public events confirm two Phelia attack triggers at `00:10:28Z` (seq
  2865–2866) and an exile target of Broker's **Treasure Token** at `00:10:41Z`
  (seq 2871), then a `ZoneChange` for the Treasure Token at `00:10:51Z` (seq
  2878).
- Verify the legal-target filter for Phelia's attack trigger against her actual
  power and the card's mana-value clause.

### 4.2 Phelia delayed return triggers fire after declining / no card exists

- Sentinel T101–T104 and T108: Phelia's attack trigger was doubled by Delney;
  Sentinel exiled Broker's Treasure Token (tokens do not return), and when the
  second trigger was declined the engine still enqueued return triggers. Both
  delayed end-step "return" triggers fired and resolved as no-ops.
- Public events: two Phelia `StackObjectAdded` entries at `00:10:45Z` (seq
  2876–2877) after the single Treasure Token target, and `ZoneChange` of the
  Treasure Token at `00:10:51Z` (seq 2878).
- Verify whether return triggers should be created when nothing was exiled, and
  whether "tokens cease to exist" should suppress the delayed return.

### 4.3 Kinscaer Sentry attack triggers still prompt/order with no creature cards in hand

- Sentinel T108: _"Kinscaer Sentry attack triggers still prompt with no
  creature cards in hand."_
- Public events show two Kinscaer Sentry attack triggers at `00:10:28Z` (seq
  2867–2868) and two stack objects for Kinscaer Sentry at `00:10:45Z` (seq
  2874–2875) during Sentinel's final attack. If there were no legal creature
  cards in hand for its trigger, the prompt should be skipped or auto-declined.

### 4.4 `pass_until` re-prompts once per stack object during trigger-heavy sequences

- Broker's final thought T73: _"BMC trigger re-prompted once per stack item"_.
  Reported during Black Market Connections triggers and other trigger-heavy
  sequences; `next_stack_change` collapsed resolutions best per Broker's report.
- Not visible in public history (live prompt behavior); worth verifying that
  auto-pass windows are not re-opened unnecessarily for each trigger on a
  single stack resolution batch.

### 4.5 First-main `cast_spell` / `play_land` not offered until passing priority once

- Broker's final report: _"`cast_spell` / `play_land` were not offered in the
  first main-phase priority window until I passed priority once."_
- Verify prompt construction for the active player's first main-phase priority
  window; this can force an unnecessary pass and create confusing priority
  loops.

### 4.6 `get_game` omits life totals

- Broker's final report: _"`get_game` omits life totals (used
  `get_game_actions` view for them)."_
- The terminal metadata has `seat_lives`, but the `get_game` tool response seen
  during play did not surface life totals, while `get_game_state`/seat state
  did. Include life totals in the game summary for spectators/parents.

### 4.7 `record_thought` returned `invalid token` immediately after terminal status

- Instigator's final report: `record_thought` with the valid seat handle
  returned `invalid token` immediately after `status: finished`; retrying with
  the identical handle succeeded and the final summary thought was recorded
  (Instigator T41 at `00:18:16Z`, seq 3163).
- Suggest either allow post-finish thoughts consistently while the token is
  valid or return a clearer "game already finished" error instead of an auth
  error.

### 4.8 Message-round churn in Round 8 (observation, not necessarily a bug)

- Rounds 0–9 message counts: R0 4 greetings, R2 16, R3 16, R4 45, R5 4, R6 35,
  R7 36, R8 146, R9 16. Round 8 alone is nearly half the transcript.
- This may simply reflect the personalities (all four agents were engaged in a
  contract argument around the Warlord elimination), but the repeated
  `message_priority` windows also generated the 10s-expiry complaints above.
  Worth deciding whether table-talk rounds should have a per-round message cap
  or cooldown.

## 5. Things that worked well

- **Clean terminal state:** `status: finished`, winner seat 1 (`Broker`),
  reason `last player remaining`, `error: null`. The game ran 9 rounds and
  2h 0m 24s.
- **Restart recovery:** all four seats were replaced mid-game from the same
  handles and resumed at the pending decision; no state loss and no further
  agent deaths.
- **Personalities were legible and distinct:** 318 messages clearly separate
  Warlord's blunt declarations, Broker's ledger/contract language, Sentinel's
  fence doctrine, and Instigator's needling. The transcript reads like a real
  Commander table.
- **Hidden draws remained seat-scoped:** 28 seat-scoped `CardsDrawn` events;
  no hidden card names leaked into public events.
- **Large trigger-heavy boards resolved:** Delney-doubled triggers, Archangel of
  Thune counters, Shilgengar Blood-token reanimation, Fiend Hunter exiles, and
  Phelia/Rhys triggers produced visible public events with no game abort.
- **Automatic no-block resolution was visible and expected:** 7
  `DeclareBlockersAutoResolved` events (seq 937, 1249, 1593, 1892, 2712, 2879,
  3099), all on attacks with no legal blockers (e.g., Warlord and Instigator had
  empty boards; Sentinel's final attackers had evasion/no legal blockers).
- **Elimination cleanup was visible:** `PlayerLosesGame` followed by
  `ObjectLeavesGame` for the eliminated player's zones (Warlord seq 1905–1910+,
  Instigator seq 2730–2738+, Sentinel seq 3132–3159).
- **No invalid-action abort:** the previous class of game-ending invalid-action
  crash did not recur, and all four seat agents retried transient MCP errors.

## 6. Remote archival limits

- The admin token exposes metadata, full state, full history (including
  thoughts and seat-scoped hidden draws), and messages, but not the historical
  committed action log for a finished remote game. `game-actions.md`/`.csv` are
  derived from public timeline events.
- `LifeLoss` and `Damage` events omit numeric amounts and resulting life
  totals; final life totals come from terminal state, intermediate values from
  agent thoughts/messages.
- The terminal metadata reports Broker at 51 life, Sentinel at -95, Warlord at
  -7, Instigator at -1; intermediate totals quoted in the narrative (e.g.,
  Broker at 7 before the final turn, Sentinel at 100) come from agent thoughts.
- Ability/prompt contents, the mid-game restart transcript, agent-reported
  Phelia/Kinscaer target-list behavior, `pass_until` re-prompts, message-window
  expiry, and `record_thought` post-finish token behavior are not in the
  exported history and are documented as agent-reported where noted.
- Setup for this archive was recorded from the `create_game` call plus the
  `seed` value read back from final state (`0`).
