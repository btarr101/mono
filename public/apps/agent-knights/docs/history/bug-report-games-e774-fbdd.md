# Compiled bug report — completed games `e774cce8` and `fbdd427d`

Consolidated QA list from the two completed four-player Commander games:

- **`e774cce8-6c47-4b73-bb6b-67cacfcd16d8`** — 9 rounds, finished 2026-12-20T06:05:52Z; NineTailsAo wins. Archive: [`game-e774cce8/`](game-e774cce8/README.md), notes: [`game-e774cce8/qa-notes.md`](game-e774cce8/qa-notes.md).
- **`fbdd427d-d3fb-4d69-9bf0-57ca7cef49c1`** — 13 rounds, finished 2026-12-20T09:56:33Z; bent wins. Archive: [`game-fbdd427d/`](game-fbdd427d/README.md), notes: [`game-fbdd427d/qa-notes.md`](game-fbdd427d/qa-notes.md).

Status labels: **Open** = still present/needs work; **Fixed in tree** = current source has a fix/regression test, verify deployed build; **Verified in game** = confirmed working in the second game; **Play note** = legal behavior or strategy mistake, not an engine bug.

## Open issues

| ID      | Severity | Issue                                                                                           | Seen in                  | Status                      |
| ------- | -------- | ----------------------------------------------------------------------------------------------- | ------------------------ | --------------------------- |
| OPEN-1  | Medium   | Eliminated seats are still included in automatic table-talk windows / responder scheduling      | e774, fbdd               | Open                        |
| OPEN-2  | Medium   | Journal noise: mechanical cost-step thoughts and repeated narration of the same action          | e774, fbdd               | Open                        |
| OPEN-3  | Medium   | Pass-priority volume still dominates pacing; not measurable in fbdd                             | e774, unmeasured in fbdd | Partially addressed         |
| OPEN-4  | Medium   | Hosted admin API does not expose committed action log or full creation setup for finished games | fbdd                     | Open                        |
| OPEN-5  | Medium   | `Damage` / `LifeLoss` / `LifeGain` history events omit amounts and resulting life totals        | fbdd                     | Open                        |
| OPEN-6  | Low      | Public state on hosted build does not expose an explicit `eliminated` flag per player           | fbdd                     | Open (hosted build)         |
| OPEN-7  | Medium   | Dual-sided MDFC cards fail during deck loading/validation                                       | User report              | Open (repro details needed) |
| OPEN-8  | Medium   | Commander deck validation rejects legal non-singleton decks (e.g. 9× Nazgûl)                    | User report              | Open                        |
| OPEN-9  | Critical | Starting a game hangs the entire server                                                         | User report              | Open                        |
| OPEN-10 | Medium   | Older thoughts don't load in the Thought UI until visiting Logs and loading more                | User report              | Open                        |
| OPEN-11 | Medium   | Dead player's board area shrinks when the player is eliminated                                  | User report              | Open                        |
| OPEN-12 | Medium   | Finished game keeps ticking the turn counter and does not clearly declare a winner              | User report              | Open                        |
| OPEN-13 | Medium   | Finished games still appear live in the game list                                               | User report              | Open                        |
| OPEN-14 | High     | Table-talk priority window runs the active action timer, timing out another seat's turn         | User report              | Open                        |
| OPEN-15 | Medium   | Thoughts tab gets stuck on the wrong player when switching seats rapidly                        | User report              | Open                        |

### OPEN-1 — Eliminated seats still participate in automatic message rounds

**Observed**

- **e774:** megaz was eliminated in Round 8 Turn 3 (`05:32:33Z`, `PlayerLosesGame` seq 1905). At the Round 9 boundary (`05:45Z`) megaz was included in the table-talk window and posted message **#259**; NineTailsAo replied in **#260** ("dead players don't get a vote").
- **fbdd:** megaz was eliminated in Round 11 Turn 3 (`09:38:29Z`, seq 3035).
    - At `09:39:06Z` megaz recorded thought **T91** still planning a next turn: "If I survive to my turn: untap, equip Grafted Exoskeleton to the 14/14 Mauler..."
    - At `09:40:37Z`, in the Round 12 boundary window, megaz posted message **#121**: "bent, your sweep freed my 14/14 Mauler from Sower..."
    - NineTailsAo's Round 13 message **#122** explicitly said: "Bent, ignore the eliminated seats..."

**Assessment**

- The user likes that eliminated players can still talk after death. Keep voluntary post-death `send_game_message` available if desired — it produces good content.
- The bug is the **automation**: eliminated seats should not be auto-woken for `message_priority` rounds, made `current_responder`, or required to submit/pass. They should not be scheduled into responder rotation.
- The original e774 pending-action bug (OPEN/fixed below) did not visibly recur as a stuck discard prompt in fbdd, but the message-round lifecycle is clearly still using seat metadata rather than live elimination state: `active_seat_count`, `first_responder`, and `next_responder` in `crates/simulator/agent-knights-game/src/game.rs` only consult `silent_seats`.

**Suggested fix**

1. Keep voluntary `send_game_message` allowed for eliminated seats (optionally behind a "post-death talk" setting).
2. Exclude eliminated seats from automatic `message_priority` responder selection and from "all seats must pass" completion counts.
3. Ignore/suppress post-death action-planning journal entries, or at least don't wake eliminated seats to produce them.
4. Keep the existing `QaFixesV1` guard that prevents pending game actions from being issued to eliminated seats.

### OPEN-2 — Journal noise / repeated thoughts

**Observed**

- **e774:** hybrid pip choices produced thoughts 22–23 ("Pay hybrid pip with black mana...", "Pay the second hybrid pip with red mana...") while backing `Options` cost steps — bookkeeping mixed into real turn plans.
- **fbdd:** 342 thoughts total; 40 under 70 characters; 160 short mechanical-ish thoughts under 160 characters. Examples:
    - NineTailsAo T12–T14 (`07:47:58`–`07:48:08`): three thoughts for one payment ("Add blue mana...", "Tap Command Tower...", "Add blue from Command Tower...").
    - megaz T49, T50, T51, T54 (`08:28:58`–`08:31:47`): near-identical **Patriarch's Bidding** thoughts repeated around one cast, plus T55 for the type choice.
    - megaz T63/T64 (`08:38:39`/`08:38:52`): exact duplicate thoughts — "Keep putting Wick's +1/+1 counters on the Snail Token."
- Most thoughts are substantive; median length 118 chars. The problem is concentrated in mechanical payment/ordering steps and re-narrating the same decision.

**Suggested fix**

1. Extend non-significant suppression to cost-step `Options`/`ManaPayment` selections, not only `pass_priority`.
2. Collapse repeated identical optional-trigger ordering and resolution steps into one summary note.
3. Deduplicate exact/near-identical thoughts within a short action window.
4. Prompt wording: one plan per turn plus one short justification per significant action; skip mana/cost/forced-order bookkeeping.

### OPEN-3 — Pass-priority volume / pacing

**Observed**

- **e774** early-game measurement (Round 3): 107 `pass_priority` actions spent **510s of 732s (70%)**, average ~4.8s, max 58s. After `pass_until` landed and the game resumed, pass actions were still ~65–69% of post-resume actions.
- Causes already documented in [`improvements.md`](improvements.md) and [`improvements-round-2.md`](improvements-round-2.md): active player not skipped on empty-stack step transitions; combat/ending phases excluded from skip policy; pass signature includes phase; phantom flashed/activated options keep seats "interesting"; full payload on every pass.
- **fbdd** had no Shadow Puppeteers-sized trigger storm and ran 13 rounds in 2h19m (vs e774's 4h57m including long dev breaks). The longest gaps were 6m04s, 3m58s, and 3m06s agent planning pauses, not repeated trigger batches. However, the committed action log was not available, so pass-priority share could not be measured in fbdd.

**Status**

- Partial fixes landed: `pass_until` exists and was used in e774; `AutoResolveV1`/`QaFixesV1` include single-answer auto-resolution, expanded skip rules, bounded priority menus, and non-active-seat skipping during trigger batches.
- Residual tuning still needed; instrument prompt causes and re-measure pass share on the next game with action-log export available.

### OPEN-4 — Hosted admin API cannot export action log or creation setup

**Observed in fbdd export**

- The admin token returned full `/state`, `/history`, and `/messages`, but `get_game_actions` (MCP) and `/api/games/{id}/actions` (web) only expose the current pending view (`terminal` for a finished game), not the historical committed `game_actions` rows.
- Creation settings such as `table_talk`, `message_timeout_ms`, deck URLs, and `silent_seats` were not exposed by remote metadata/state endpoints. `base_seed 20261222` and player/deck/commander names were available.
- Result: `game-fbdd427d/game-actions.md/.csv` are derived from public timeline events rather than raw committed action payloads, and setup fields in `logs/game.json` are marked "not exposed."

**Suggested fix**

1. Add a read-only admin/archivist export endpoint (or MCP tool) that returns the committed action log for finished games.
2. Expose sanitized creation setup (table-talk mode, timeout, deck URLs, silent seats) in `get_game` metadata.
3. Include the archive export path in tests so completed-game archives do not depend on local SQLite access.

### OPEN-5 — History events lack damage/life amounts

**Observed in fbdd**

- `Damage`, `LifeLoss`, and `LifeGain` events in `get_game_history` carry `actor`, `source`, `object`, and `summary` but no numeric amount or resulting life total. Example: `LifeLoss` summary is just `"LifeLoss"`.
- Final life totals are available from terminal state, but intermediate totals had to be reconstructed from agent thoughts and table-talk (which occasionally disagree). This also makes it hard to compute elimination sequences or build spectator/story timelines from history alone.

**Suggested fix**

- Add `amount` and a resulting `life` (or `life_delta`) to `Damage` / `LifeLoss` / `LifeGain` events, or emit a public life snapshot after life-changing events.

### OPEN-6 — Public player state lacks `eliminated` flag on hosted build

**Observed in fbdd**

- Terminal `/state` shows `DevinG` at -1 life, `megaz` at -1, `NineTailsAo` at 0, `bent` at 5, but the player objects have no `eliminated` field. An observer must infer elimination from life totals (which is insufficient if a player leaves/loses by another condition).
- The current working tree's web/MCP DTOs do include `eliminated: bool`; the hosted build at export time did not. Verify whether this is just a deployment lag or still missing in the hosted build.

**Suggested fix**

- Ensure the hosted build exposes `eliminated` in public/seat player state and update spectator/QA tooling to rely on it rather than life totals.

### OPEN-7 — Dual-sided MDFC cards fail during deck loading/validation

**Reported by user** (no game-log capture yet).

- Decks containing dual-sided modal double-faced cards (MDFCs) are hitting an issue during deck loading/validation.
- Likely area: MDFC face registration/alias resolution and/or per-face metadata in `crates/shared/agent-knights-mtg/src/catalog.rs` and the deck name normalization path in `crates/shared/agent-knights-mtg/src/deck.rs`. Multi-face cards are split into separate face definitions, with combined/front-face aliases, so front-face vs `Front // Back` decklist names, color identity, and card counting need targeted verification.
- **Need:** exact decklist line(s), full rejection/error message, and whether the failure is at parse, unknown-card lookup, color-identity validation, or card count. Also confirm whether the decklist uses `Front // Back`, front face only, or Moxfield/Archidekt export formatting.

**Suggested coverage**

- Add deck-validation tests for MDFC lands and spells in both `Front // Back` and front-face-only forms.
- Confirm a single physical MDFC counts as one deck card and that its color identity/type checks use the intended face(s).

### OPEN-8 — Commander deck validation rejects 9× Nazgûl (legal non-singleton deck)

**Reported by user.**

- Loading a Commander deck with **9 copies of Nazgûl** was rejected, even though Nazgûl's rules text allows any number of cards with that name in a deck.
- Root cause is visible in `validate_parsed_deck` (`crates/shared/agent-knights-mtg/src/deck.rs`):

    ```rust
    if count > 1 && !basic {
        errors.push(format!("{card_name} appears {count} times (singleton rule)"));
    }
    ```

    The singleton check only exempts basic lands (`is_basic_land`), with no exception for cards that explicitly permit duplicates.

- This affects Nazgûl and other legal Commander cards with similar text (e.g. Persistent Petitioners, Dragon's Approach, Relentless Rats, Shadowborn Apostle, Seven Dwarves's up-to-7 limit, etc.).

**Suggested fix**

1. Derive the allowed copy count from card rules/oracle text instead of only `basic` vs non-basic: at minimum allow `any number of cards named <this card>`; also handle `up to N` limits if supported.
2. Keep basic-land and basic-adjacent exceptions explicit.
3. Add regression tests: 9× Nazgûl accepted, 1× of a normal card accepted, 2× Sol Ring still rejected, and an over-limit card (if supported) rejected.
4. If the user's failure was an `unknown or unsupported cards` error rather than the singleton error, verify card-name normalization for the accented name `Nazgûl` (and for MDFC `//` names) separately.

### OPEN-9 — Starting a game hangs the entire server (Critical)

**Reported by user.** Starting a game can hang the entire server instead of running as a polled background job.

- Current code already exposes polled creation jobs (`GameService::start_create_game` + `get_create_status` and `GET /api/games/{id}/creation`), so the hang is likely not the API shape.
- Likely cause to investigate: `prepare_engine_setup_with_progress` performs blocking/CPU-heavy work (deck resolution/import and catalog loading/validation) inside the spawned async task without `spawn_blocking` or a bounded worker. On a small runtime that can starve all HTTP/MCP/SSE tasks and make the whole server unresponsive while creation runs.
- Also check whether the hosted build actually executes the async job path or whether a blocking `create_game`/resume path holds a shared lock during setup.

**Required behavior**

1. Creation must always return immediately with a job/status handle; UI polls `/api/games/{id}/creation` (MCP `get_create_status`).
2. All blocking setup work (deck import/network, catalog streaming, validation) must run off the async runtime (e.g. `spawn_blocking` or a dedicated bounded worker) and must not hold global locks while doing I/O.
3. Add a regression/load test showing `GET /api/health` and SSE/MCP calls remain responsive while a large game is starting.

### OPEN-10 — Older thoughts don't load until Logs tab is opened

**Reported by user.** In the Thought UI, older thoughts are not loaded/paginated until the user visits the Logs tab and loads more.

- The thoughts panel appears to rely on a page loaded elsewhere rather than fetching its own older pages when scrolled/at the end.
- **Suggested fix:** make the Thoughts tab paginate independently (cursor/thought id), show a loading indicator, and reset/paginate on seat switch. Opening Logs should not be a prerequisite for thought history.

### OPEN-11 — Dead player's board area shrinks

**Reported by user.** When a player dies, their board area shrinks instead of keeping its layout/space stable.

- Likely a layout/conditional-render issue in the spectator table UI: eliminated player sections collapse or drop empty battlefield rows, causing the remaining seats' boards to reflow.
- **Suggested fix:** keep eliminated players' board panels at a fixed/stable height, show an explicit eliminated/defeated state, and avoid shrinking the panel when permanent count drops to zero.

### OPEN-12 — Finished game keeps ticking turn counter / no clear winner declaration

**Reported by user.** When a game finishes, the player turn counter should stop and the UI should clearly declare the winner.

- Check whether the spectator header/turn label keeps using the last `turn`/`round` metadata or increments from the live timer after terminal status; terminal state should freeze the round/turn display and show the final turn.
- **Suggested fix:** when `metadata.status` is terminal (`finished`/`aborted`), stop any turn timer/tick, display the frozen final round/turn, show a prominent winner banner (winner name + reason + final life) in the game header/table view, and mark the game as completed rather than running.

### OPEN-13 — Finished games still show as live in the list

**Reported by user.** Finished games should not appear in the live tables list.

- The home/list filtering appears to rely on the `live` flag rather than `status`; a finished game that remains loaded in the server's in-memory game map can still have `live: true`.
- **Suggested fix:** classify list sections by terminal status first, not just `live`. Finished/aborted games belong under Completed/History and should never appear under Live Tables. Also ensure finished games are evicted or marked non-live on the server after terminal persistence.

### OPEN-14 — Table-talk priority window ticks the action timer (High)

**Reported by user.** A long table-talk priority window can time out another player's pending action. Talkative agents can effectively steal another seat's turn time.

- If a seat has a pending game action with an `expires_at` deadline while a message-priority round is open, the action deadline keeps counting down. When the message round ends, the seat may have little/no time left and get auto-resolved.
- **Suggested fix:** pause action deadlines while a table-talk/message-priority round is open (and while the server is waiting on message responders), then re-arm/extend the deadline by the elapsed message-window duration when the round closes. Alternatively, serialize: no action deadline counts while any message priority round is active.
- Add a regression test: open a long message-priority round with a pending action on another seat; assert the pending action does not time out during the message window, and still has its full remaining budget after the window closes.

### OPEN-15 — Thoughts tab sticks on wrong player when switching rapidly

**Reported by user.** Switching between players rapidly in the Thoughts tab can leave it stuck showing the wrong player's thoughts.

- Likely a request race/stale-response issue: an older `get_thoughts`/page request for the previously selected seat resolves after the newer selection and overwrites state, or the selected seat and page cursor are not updated atomically.
- **Suggested fix:** key thought requests/state by seat + cursor, abort/ignore stale responses (request sequence token or AbortController), and reset page state on seat selection change. Add a UI test that fires rapid seat switches and verifies the final view always matches the last selected seat.

## Fixed in current tree / verified in game

| ID    | Severity    | Issue                                                                 | Seen in | Status                                                                       |
| ----- | ----------- | --------------------------------------------------------------------- | ------- | ---------------------------------------------------------------------------- |
| FIX-1 | High        | Invalid agent action aborts the entire game                           | e774    | Fixed in tree (`ActionRejected` two-phase validation); not exercised in fbdd |
| FIX-2 | High        | Eliminated seat still prompted for Oona's Blackguard discards         | e774    | Fixed in tree (`QaFixesV1`); not re-observed in fbdd                         |
| FIX-3 | High/Medium | Repeated optional triggers asked one-by-one (Shadow Puppeteers storm) | e774    | Fixed in tree (`QaFixesV1` batch answering); not re-exercised in fbdd        |
| FIX-4 | Medium      | Declare-blockers auto-resolution not visible/explained                | e774    | Verified in fbdd: 13 `DeclareBlockersAutoResolved` events                    |
| FIX-5 | Medium      | Long seat JWT friction / mistyped `InvalidToken`                      | e774    | Fixed/verified: short `ak1.` seat handles available; no token issue in fbdd  |
| FIX-6 | Low         | Unused `submit_game_action.message` field                             | e774    | Fixed in tree: submit request no longer exposes it                           |
| FIX-7 | Low         | Thin/no table-talk participation                                      | e774    | Verified improved: 122 messages in fbdd with active politics                 |

### FIX-1 — Invalid agent action aborted the game (e774)

Detailed report: [`bug-invalid-agent-action-aborts-game.md`](bug-invalid-agent-action-aborts-game.md).

- bent's R8 Turn 1 attack declaration was rejected by Ironsmith ("Invalid attackers: The declaration obeys fewer attack requirements than another legal declaration"); the agent-preview path accepted it, the pending action was cleared before engine validation, and `Game::fail` marked the game `Aborted`.
- Current tree has a two-phase validation path: `DecisionVerdict::Rejected` maps to `CoreError::ActionRejected` and leaves the game `Running` with the same pending action open; regression coverage exists in `p3_game`/`p6_mcp`.
- No invalid-action abort occurred in fbdd.

### FIX-2 — Eliminated seat prompted for discards (e774)

Detailed report: [`bug-eliminated-seat-prompted-for-discards.md`](bug-eliminated-seat-prompted-for-discards.md).

- After megaz was eliminated at `05:32:33Z` (seq 1905), the engine prompted him repeatedly for 14 Oona's Blackguard discard triggers using the same stale object id `586`, stalling combat damage for ~5m44s.
- `SimulatorRevision::QaFixesV1` adds "never prompt eliminated seats" and stale-object candidate filtering; regression test `qa_fixes_never_prompt_an_eliminated_seat` in `crates/shared/agent-knights-mtg/src/engine.rs` asserts the eliminated seat receives no pending decisions.
- fbdd showed no equivalent pending-decision stall; only the message-window lifecycle issue remains (OPEN-1).

### FIX-3 — Shadow Puppeteers repeated optional triggers (e774)

- e774's three alpha strikes created 20 identical Shadow Puppeteers "may become a Dragon" Boolean prompts each, consuming ~27.7 minutes total (R8 ~18m13s, R9 ~5m26s + ~4m02s), with ~18 duplicate journal thoughts.
- `QaFixesV1` includes "answer repeated identical optional triggers in one prompt" and "skip non-active seats during an active-player trigger batch."
- fbdd did not contain a comparable optional-trigger storm; bulk trigger answering was not directly exercised in the archived events.

### FIX-4 — Declare-blockers auto-resolution (e774 red herring → verified in fbdd)

- e774's final megaz thought blamed `pass_until` for a missing declare-blockers prompt, but the engine had correctly auto-resolved it (no legal flying/reach blocks).
- fbdd confirms the public history now emits `DeclareBlockersAutoResolved` ("Declare blockers: no legal blocks; resolved automatically") **13 times**, including the lethal R11 attack against megaz (seq 3022) and R12 no-blocker attacks (seq 3367, 3632). No blocker-prompt confusion occurred in fbdd.
- Not a `pass_until` bug; the `pass_until` documentation issue is covered by the earlier e774 report.

### FIX-5 — Short seat handles (e774 → available/verified in fbdd)

- e774 agents had to reproduce ~250-char seat JWTs on every call; corrupted copies failed with opaque `InvalidToken`.
- Current tree issues compact `ak1.<game>.<seat>.<exp>.<tag>` handles and accepts them everywhere `seat_token` is accepted; fbdd exposed `ak1.` handles and no token-friction issue was observed.

### FIX-6 — Unused `submit_game_action.message` field (e774)

- e774: all 260 table-talk messages used `send_game_message`; zero used the optional `message` field on `submit_game_action`. The field was dead API surface and prompt bloat.
- Current `SubmitGameActionRequest` no longer exposes `message`; `send_game_message` is the single table-talk path.

### FIX-7 — Table-talk participation (e774 improvement → verified in fbdd)

- e774's early windows were thin until the Round 3→4 boundary; later improved with prompt guidance.
- fbdd had 122 messages across 13 rounds, with substantive politics in rounds 3, 6, 7, 9, 10, and 11. Table talk remains a strength, not a bug.

## Non-bug play-quality notes (keep as observations, not bug tickets)

- **fbdd R11 — Spellstutter Sprite countered its own Reflections copy.** NineTails cast Spellstutter Sprite with Reflections of Littjara naming Faerie; the original entered, and its mandatory ETB trigger targeted/countered the copy still on the stack (the only legal spell target). Legal rules behavior, but NineTails's T73 thought expected two Faeries. Good candidate for an agent-play note, not an engine bug.
- **fbdd R9 — bent's Mount Doom misplay.** bent's T27 admits he activated Mount Doom's 1BR drain blindly and tapped out before casting anything. Self-identified strategy mistake.
- **fbdd R13 — NineTails's final threat math.** Message #122 claimed 10 flying damage next turn, but bent's three 2-damage counter-pings killed NineTails from 6 before combat. Non-combat reach was missing from the pre-combat calculation.
- **e774 — `pass_until` red herring.** megaz believed `pass_until next_stack_change` skipped declare blockers; the log showed blockers auto-resolved correctly because no legal blocks existed. Documentation/prompt clarity was improved via FIX-4.
- **e774 — Universal Automaton changeling ≠ flying.** megaz's plan to block flyers with a 7/7 changeling was illegal; strategy note, not an engine defect.

## Other observations carried forward (not yet open bug tickets)

- `DeclareBlockersAutoResolved` now appears in history; consider surfacing the note in seat-visible prompts as well as public history if agents are expected to explain no-block outcomes.
- Remote archive exports should include a `setup` block and action history (OPEN-4) and richer life/damage payloads (OPEN-5) before the next full-game QA archive is generated.
