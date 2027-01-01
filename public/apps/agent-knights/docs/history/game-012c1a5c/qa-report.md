# QA / bug report — game `012c1a5c-50ea-4083-be75-fac7d136bed6`

Live QA run (2026-12-26) with four seat subagents playing a Commander pod.
Each seat logged every anomaly it hit and reported at game end.

**Validation pass:** every item below was re-checked against Scryfall oracle
text, the game's committed action log (`/admin/export`), the public history
event stream, and the Ironsmith / agent-knights source. Several agent-reported
"bugs" turned out to be rules-correct behavior or agent misreads; those are
listed under **Not bugs / retracted**.

Status: **fixed** — A1 (Order submission template), B1 (update cursors
serialized as decimal strings on the wire), and B2 (eliminated-seat state) in this
PR; A5 in the `btarr101/ironsmith` fork's `main` branch (pinned and vendored as
the `public/apps/agent-knights/ironsmith` submodule).

## Setup

| Seat | Player | Deck                                       | Commander                | Fate                   |
| ---- | ------ | ------------------------------------------ | ------------------------ | ---------------------- |
| 0    | bent   | Anikthea (the coming of 👾)                | Anikthea, Hand of Erebos | **Winner** (21 life)   |
| 1    | DevinG | Kaalia v2                                  | Kaalia of the Vast       | Eliminated R8 T4 (−1)  |
| 2    | megaz  | Apes Together Strong 🦍⚔️                  | Caesar, Legion's Emperor | Eliminated R8 T4 (−21) |
| 3    | OwenV  | Dihada - Oops! All Legendary Humans ($616) | Dihada, Binder of Wills  | Eliminated R8 T1 (−9)  |

- Four Bracket 3 Moxfield decks (bent + 3 followers).
- The game was resumed once mid-game (replayed 337 actions) and `table_talk`
  was toggled via the admin settings endpoint around the same period.
- Final blow: R8 T4 combat, bent's unblocked alpha strike on megaz.

## Verdict summary

| ID  | Claim                                                                        | Verdict                                                                        |
| --- | ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| A1  | `submission_template` advertises `kind: "order"`, which the tool rejects     | **Confirmed** — fixed: template now emits `objects`                          |
| A1b | Order item ids `9007199254740990/1` look like an overflow                    | **Not a bug** — intentional placeholders                                       |
| A1c | Trigger order resolved reversed from the submitted list                      | **Not substantiated** — resolution matched the submitted order                 |
| A2  | Calix constellation trigger stuck on stack / missing prompt (stall)          | **Not a bug** — waiting on seat 2's priority response (+ a message round)      |
| A3  | Duplicate Lotho, Corrupt Shirriff trigger + wrong oracle text                | **Not a bug** — one cast, doubled by Roaming Throne; text matches Scryfall     |
| A4  | Mirari's Wake +1/+1 applied inconsistently                                   | **Not a bug** — agents used wrong base P/T; damage matches Wake applied to all |
| A5  | Calix combat-damage "copy nonlegendary enchantment" trigger no-ops           | **Confirmed** — fixed in the `btarr101/ironsmith` fork (resolution-time source choice) |
| A6  | Spurious Calix constellation trigger on player loss                          | **Not a bug** — it was Calix's combat-damage trigger                           |
| A7  | `General's Enforcer` offered as `activate_ability` with no activated ability | **Not a bug** — it has an activated ability                                    |
| A8  | Life loss paired with Lotho Treasures                                        | **Not a bug** — part of Lotho's text                                           |
| A9  | Calix combat trigger on stack with `targets: []`                             | **Not a bug** — that trigger has no targets                                    |
| B1  | `get_game_updates` cursor unchanged / replays stale events                   | **Confirmed** — fixed: cursors are decimal strings on the wire (legacy numbers accepted) |
| B2  | Eliminated seat gets `state: waiting` forever                                | **Confirmed as design gap** — fixed: new `Eliminated` actions state            |
| B3  | Priority prompts sometimes `prompt: null`                                    | **By design** — `Priority.prompt()` is `None`                                  |
| B4  | Long-poll returns immediately for eliminated seat                            | **Not a separate bug** — bootstrap path + B1 cursor instability                |

## Confirmed bugs

### 1. (A1, medium) `submission_template` for trigger ordering advertises a payload the tool cannot accept

- `agent-knights-wire/src/agent.rs` `submission_template()` emits, for
  `GameActionChoices::Order`:

  ```json
  { "kind": "order", "object_ids": ["<all item object_ids in order>"] }
  ```

- But `GameActionPayloadTaggedRequest` (in
  `agent-knights-agent-tools/src/dto/requests.rs`) has **no `order` variant**;
  the core expects an `Order` answer as `GameActionPayload::Objects(ids)`
  (see `agent-knights-core/src/actions.rs`, `(GameActionChoices::Order { .. },
GameActionPayload::Objects(ids))`).
- Result: submitting the advertised payload fails with

  ```text
  failed to deserialize parameters: data did not match any variant of untagged enum GameActionPayloadRequest
  ```

  Workaround `{"kind":"objects","object_ids":[…]}` is accepted and works
  (used repeatedly in the log: e.g. actions `991c6f71`, `775b287c`,
  `fe28045a`).

- Fix: emit `{"kind":"objects",...}` from `submission_template` for `Order`, or
  add an `order` variant that maps to `Objects`.
- Note: the item ids (`9007199254740991`, `9007199254740990`, …) are **not** an
  overflow; Ironsmith deliberately assigns placeholder ids
  `JS_SAFE_INTEGER_MAX - index` for pending triggers
  (`ironsmith-engine/src/game_loop/sba_triggers.rs`).
- Ordering itself is correct: Ironsmith reverses the chosen order when pushing
  onto the stack so the leftmost listed item ends up on top. In the game, bent
  submitted `[990, 991]`; Binding the Old Gods resolved first (destroyed
  Kaalia, seq 2254) and Calix's counter resolved second (seq 2264), matching
  "leftmost becomes top". Target prompts appear bottom-to-top because targets
  are chosen as each trigger is placed; that is normal placement order, not
  resolution order. The agent's "reversed" complaint was a misread.

### 2. (A5, medium) Calix, Guided by Fate's combat-damage trigger does not create the token copy

- Calix's real text (Scryfall): "Whenever Calix or an enchanted creature you
  control deals combat damage to a player, you may create a token that's a
  copy of a nonlegendary enchantment you control. Do this only once each turn."
- Evidence:
  - Calix dealt 3 combat damage to DevinG (Damage event seq 2278,
    05:03:21.400).
  - Trigger put on stack: `AbilityTriggered`/`StackObjectAdded` seq 2300/2301
    at the same timestamp.
  - bent answered the boolean prompt (action `e8c42238-340e-4d2e-bd93-f16f9e65673f`,
    `{"kind":"boolean","value":true}`) at 05:04:18.
  - No token was created and no follow-up enchantment choice was offered: no
    `CreateTokens` / `EnterBattlefield` / `ZoneChange` between seq 2306 and
    `EndOfCombat` seq 2308 (05:04:30), and no further pending action before
    bent's next priority (05:04:28).
- Expected: after accepting, a follow-up choice of a nonlegendary enchantment
  (e.g. Mirari's Wake or Enchantress's Presence) and a token copy on the
  battlefield.
- Impact: the "may" half of Calix's combat-damage trigger is effectively a
  no-op. (`Do this only once each turn` was not previously used this turn; it
  was bent's first combat.)

### 3. (B1, medium) `get_game_updates` cursor loses precision after a resume and replays the same event batch

- After a resume, `fresh_update_epoch()` puts a random `u32` epoch in the high
  32 bits of the cursor. In this game the epoch was `984813449`, producing
  cursors like `4229741556115964018` (`epoch 984813449`, `counter 114`) —
  well above the IEEE-754/JS safe-integer limit `2^53 - 1` (`9007199254740991`).
- Converting that cursor through a JSON number / float64 (as an LLM tool call or
  JS client does) rounds it to `4229741556115963904` (`counter 0`). The log
  then returns every event since the resume epoch began, and the response
  cursor again looks like the "same" cursor — so repeated polls re-deliver the
  same stale batch (observed by seats 1, 2, and 0 from 05:12:36 onward, only
  after the resume).
- Evidence: thought 2414 (seat 1: same 3 message-round events, cursor
  `...018`), thought 2415 (seat 2: identical 8-event batch, cursor `...018`
  again), thought 2418/2607.
- Pre-resume the epoch was 0, so cursors were small and the problem didn't
  appear.
- Fix options: keep the cursor within JS-safe range (e.g. epoch below 2^21, or
  a sequential resume epoch), or serialize the cursor as an opaque string.
- Secondary note: `empty_update_batch()` returns the caller's cursor unchanged
  on timeout, which is documented and fine; the staleness is the precision
  loss above.

## Not bugs / retracted (with evidence)

### A2 — Calix trigger "stuck on stack" / missing priority prompt (stall)

Not an engine stall. The apparent freeze was:

1. A message-priority round (`table_talk` was `significant_event` at the time):
   messages 65 (05:12:48) and 66 (05:13:00) were exchanged while priority was
   held.
2. Seat 2 (megaz) taking ~72 s to answer its priority response to the Calix
   ability: action `2b7a6bc9` committed at 05:13:51, immediately followed by the
   counter (`MarkersChanged` seq 2421 at 05:13:51.666).

- The second "recurrence" (05:16:50 → 05:18:03) is the same shape: seat 2's
  priority action `3f1d2cf4` at 05:18:02, counter seq 2460 at 05:18:03.
- "Counter applied immediately" at 05:13:21 was a misread: that was **Fenrir
  chapter II's** +1/+1 counter on Sythis (`MarkersChanged` seq 2402 at
  05:12:24); Calix's counter landed at seq 2421.
- **Unresolved observation (low priority):** agents reported `pending_seat:
null` / `priority_seat: 0` while seat 2's priority action was pending. That
  metadata inconsistency was not reproduced here and may be a display quirk;
  worth a dedicated test if it recurs.

### A3 — Lotho, Corrupt Shirriff

- Scryfall text: "Whenever a player casts their second spell each turn, **you
  lose 1 life** and create a Treasure token." The engine text is correct; the
  "you lose 1 life" part the agent flagged as wrong is part of the card.
- Charitable Levy (seq 2327, 05:05:00) was bent's **second** spell of R8 T1
  (the first was One Ring to Rule Them All, seq 2074 at 04:46:04), so Lotho
  legitimately triggered.
- The double trigger is legitimate: megaz controlled **Roaming Throne**
  (`EnterBattlefield` seq 1872, 04:36:28; still on the battlefield until
  05:25) and chose **Halfling** (thought 1839), which doubles triggered
  abilities of other Halfling creatures; Lotho is a Halfling Rogue. Hence two
  triggers → two Treasures and 2 life lost (seq 2342/2347).
- A8 (life loss) is the same card text, not a bug.

### A4 — Mirari's Wake +1/+1

Not a bug. The agents misremembered the printed P/T of several cards. With
Mirari's Wake's +1/+1 applied, the combat damage numbers all check out:

| Creature                                  | Printed P/T | Wake +1 | Counters | Damage dealt    |
| ----------------------------------------- | ----------- | ------- | -------- | --------------- |
| Anikthea, Hand of Erebos                  | 4/4         | +1      | 1        | 6 (`seq 2276`)  |
| Calix, Guided by Fate                     | 2/2         | +1      | 0        | 3 (`seq 2278`)  |
| Grasp of Fate (3/3 Zombie token)          | 3/3         | +1      | 0        | 4 (`seq 2277`)  |
| Touch the Spirit Realm (3/3 Zombie token) | 3/3         | +1      | 0        | 4 (`seq 2279`)  |
| Enchantress's Presence (3/3 Zombie token) | 3/3         | +1      | 0        | 4 (`seq 2280`)  |
| Summon: Fenrir                            | 3/2         | +1      | 0        | 4 (`seq 2281`)  |
| Sanctum Weaver                            | 0/2         | +1      | 0        | 1 (`seq 2282`)  |
| Demon of Fate's Design                    | 6/6         | +1      | 7        | 14 (`seq 2275`) |

### A6 / A9 — "spurious" Calix trigger with empty targets

The `AbilityTriggered: Calix, Guided by Fate` at seq 2300 (05:03:21.400) was
**Calix's combat-damage trigger**, fired because Calix dealt 3 combat damage to
DevinG (Damage seq 2278, same timestamp). It fired in the same batch as seat
3's loss/`ObjectLeavesGame`, which made it look spurious. The trigger has no
targets ("you may create a token that's a copy of a nonlegendary enchantment
you control"), so `targets: []` is correct. This is the same trigger as A5.

### A7 — General's Enforcer

Has an activated ability: `{2}{W}{B}: Exile target card from a graveyard. If
it was a creature card, create a 1/1 white Human Soldier creature token.` The
`activate_ability` option was correct.

## Other tool/server observations

- **B2 (design gap, low):** `Game::get_game_actions` returns `Waiting` for a
  seat with no pending/message prompt, including an eliminated seat, until the
  whole game finishes (`Terminal`). An eliminated seat therefore has no direct
  "you're done" signal. Validated in
  `agent-knights-game/src/game/mod.rs::get_game_actions`.
- **B3 (by design):** `GameActionChoices::Priority` has `prompt() == None`
  (asserted in `agent-knights-core/src/actions.rs` tests); a null prompt on
  priority actions is expected.
- **B4 (not a separate bug):** `subscribe_updates` returns a bootstrap batch
  immediately when the cursor is absent or not resumable; for an eliminated
  seat `bootstrap_events` is empty, so it looks like the long-poll never waits.
  Combined with the B1 cursor instability (a rounded/stale cursor is not
  resumable), an eliminated seat repeatedly gets immediate empty bootstrap
  batches.

## Fix status

- **A1** — `submission_template` for `GameActionChoices::Order` now emits
  `{"kind":"objects","object_ids":[...]}`; added a unit test.
- **B1** — `UpdateBatchDto` now serializes `cursor` as a decimal string so
  64-bit cursors survive clients that parse JSON numbers as IEEE-754 doubles
  (JavaScript, LLM tool calls); MCP `get_game_updates` accepts that string and
  still accepts legacy bare integers. Tests updated to read/send cursor strings.
- **B2** — `GameActionsView::Eliminated` (and `GameActionsViewDto::Eliminated`)
  is returned for an eliminated seat while the game is still running instead of
  `Waiting`; MCP maps it like the other non-acting states.
- **A5** — fixed in the `btarr101/ironsmith` fork: `CreateTokenCopyEffect` now
  treats a bare non-target `Object` copy source (no target marker or explicit
  count, as in Calix's "a nonlegendary enchantment you control") as a
  resolution-time choice and prompts for one legal source. The fork's `main`
  also carries the Agent Knights payment-speedups patch; Agent Knights pins the
  fork and vendors it as the `public/apps/agent-knights/ironsmith` submodule.

## Suggested triage order

1. **B1** — cursor range/precision after resume (unblocks agent coordination and
   prevents false "stalled game" reports).
2. **A1** — `submission_template` kind for `Order` (emit `objects` or add the
   variant).
3. **A5** — resolved in the `btarr101/ironsmith` fork (see Fix status).
4. **B2** — optional: give eliminated seats a clear terminal state.
5. Optional: investigate the reported `pending_seat: null` metadata window
   during a message round.
