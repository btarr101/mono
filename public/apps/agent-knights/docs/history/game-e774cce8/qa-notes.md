# QA notes — game `e774cce8-6c47-4b73-bb6b-67cacfcd16d8`

This file is self-contained: all findings below are supported by the data in
this folder (`transcript.md`, `game-actions.md`/`csv`, `logs/timeline-events.jsonl`,
`logs/thoughts.md`).

## 1. Bug: eliminated seat still prompted for choices

**What happened**

- megaz (seat 1) was eliminated by NineTailsAo's faerie attack in Round 8
  Turn 3: combat damage at `05:32:33.705Z` took him to -1 life;
  `PlayerLosesGame` is timeline seq **1905**.
- The same damage created **14 Oona's Blackguard discard triggers** (stacked at
  `05:32:36.779Z`, seq 1937–1950).
- The engine continued to ask the eliminated megaz to choose a discard far
  after he had lost: `{"Objects":[586]}` submitted repeatedly starting at seq
  **1223** (`05:32:53Z`), then seq 1225, 1227, 1229, 1231, 1233, 1235, 1237,
  1239, 1241, 1243, 1245, 1247, 1249 — the **same object id 586 every time**.
- NineTailsAo passed with `PassUntil: next_stack_change` between prompts. The
  game stayed in **combat damage step**, `pending_seat: 1` (eliminated), from
  `05:32:33Z` to `05:38:20Z` (**~5m 44s**).
- megaz's journal filled with duplicates: thoughts 38–52 ("Eliminated;
  discarding to Oona's Blackguard trigger.").

**Expected**

- A seat that has lost the game must not receive new pending actions.
- Triggers that make a departed player discard should resolve without prompting
  them (or be dropped).
- Objects owned by eliminated players should not be offered as choices.

**Secondary instance:** at the Round 9 boundary (`05:45:17Z`) the eliminated
megaz was included in the table-talk window and posted message **259**
("NineTails broke the truce and killed me — bent, wipe the flyers now or they
run the table."); NineTailsAo replied in message **260** ("megaz is eliminated —
dead players don't get a vote.").

**Suggested fix**

1. Clear/disable pending actions for a seat when it loses; exclude eliminated
   seats from pending-seat selection and message windows.
2. Drop or no-op triggers referencing a departed player.
3. Filter choice candidates against live game state.
4. Regression test: lethal combat damage + discard triggers on the eliminated
   player → no prompts for that seat, game advances normally.

## 2. Improvement: repeated optional triggers are a prompt/time sink

**What happened**

- Shadow Puppeteers triggers "Whenever a creature you control with flying
  attacks, you may have it become a red Dragon with base power/toughness 4/4
  …" once per attacker, doubled by Roaming Throne.
- Each alpha strike created **20 triggers**, and each copy was its own Boolean
  prompt, answered one at a time with a full agent round-trip
  (`{"Boolean":false}` → `PassUntil` → next trigger):

| Event | Time span | Cost |
|---|---|---|
| Round 8 alpha strike vs megaz (20 triggers) | 05:12:59 → 05:31:12Z | ~18m 13s |
| Round 9 alpha strike 1 vs bent (20 triggers) | 05:45:35 → 05:51:01Z | ~5m 26s |
| Round 9 alpha strike 2 vs bent (20 triggers) | 06:01:14 → 06:05:16Z | ~4m 02s |

- Total: **~27.7 minutes** spent declining identical optional triggers.
- Journal spam: ~18 near-duplicate thoughts ("Decline Dragon transformation;
  no combat impact." / "Decline Dragon form.") in the Round 8 storm, and
  thoughts 86–105 across the Round 9 storms.
- `PassUntil: next_stack_change` doesn't help: every trigger resolution is a
  stack change, so the auto-pass expires each time.
- Decision-quality note: declining all triggers was also a misplay — the 2/2
  tokens (and Alela, Bandit, Blackguard) would become 4/4 (tokens 4/4 plus
  counters), which would have made the first Round 9 strike lethal. The agent
  applied the "already a 4/4 flyer" logic for Shadow Puppeteers itself to all
  copies.

**Proposed fix**

1. Bulk-answer identical optional triggers (`accept all` / `decline all` /
   `decide each`) per trigger batch.
2. Record one batch summary thought instead of one per copy.
3. Don't wake non-active seats once per trigger copy.
4. Auto-decline only genuinely no-op optional triggers.

## 3. `pass_until` was blamed for a blocker prompt that never existed

- megaz's final thought (seat 1, thought 53): "after NineTails' all-in Faerie
  attack and Shadow Puppeteers triggers, I used pass_until next_stack_change
  and missed the declare-blockers prompt, taking lethal."
- The log refutes this:
  - All 10 attackers in the Round 8 strike had flying (Alela, Oona's Blackguard,
    Blightwing Bandit, Shadow Puppeteers, six Faerie Rogue tokens). megaz's
    board was Wick 2/4, Universal Automaton 7/7, Azure Beastbinder 1/3, Nezumi
    Shadow-Watcher 1/1, Drainpipe Vermin 1/1 — none had flying or reach, and
    his flying-capable Mothdust Changeling had been sacrificed to Wick on his
    own turn. Universal Automaton has changeling (all creature types), not
    flying.
  - With zero legal blocks, `auto_blockers_choice` returns an empty declaration
    (`crates/shared/agent-knights-mtg/src/decision.rs:137-140`), so declare
    blockers auto-resolved: **10× `CreatureAttackedAndUnblocked` at 05:32:26.797Z**.
  - megaz's last `PassUntil` before blockers was seq **1186** (`05:23:51Z`,
    during the trigger batch) and expired on the next stack change. His actions
    at seq 1216 (`05:31:46Z`) and 1219 (`05:32:26Z`) were plain `Priority`
    passes. His `PassUntil: next_stack_change` (seq **1220**) was committed at
    `05:32:33.581Z` — after blockers and 0.12s before damage.
- Related semantics surprise: `auto_pass_expired` returns `false` for
  `PassUntil::NextStackChange` while the turn and stack fingerprint are
  unchanged, so once submitted with an empty stack it persists across
  phase/step changes until a stack object appears or the turn ends. That only
  skips priority windows, never attacker/blocker declarations.

**Proposed fix**

1. Prompts/docs: state explicitly that `pass_until` only auto-passes priority
   windows and never skips attacker/blocker/target/discard decisions.
2. Tell the seat when declare blockers auto-resolves because there are no legal
   blocks (seat-visible note or history entry).
3. Document `next_stack_change` expiry accurately in the tool description.
4. Suppress journaling for seats that have already lost the game.

## 4. Other QA observations in this game

- **Mechanical cost steps journaled thoughts** (Round 8 Turn 1): bent's hybrid
  pip choices produced thoughts 22–23 ("Pay hybrid pip with black mana…",
  "Pay the second hybrid pip with red mana…"), backing `Options` seq 1066/1067
  and `ManaPayment` seq 1068 — pure bookkeeping mixed into real turn plans.
- **`submit_game_action` message field unused:** all 260 table-talk messages
  went through `send_game_message`; zero action submissions used the optional
  `message` field.
- **Seat token friction:** agents had to reproduce long seat JWTs on every seat
  tool call; the long strings drift in long contexts and fail verification with
  an opaque `InvalidToken`. A short per-seat handle (e.g.
  `ak1.e774cce8.2.7f3a9c2d`) accepted wherever `seat_token` is accepted would
  fix this.
- **Early-game history lag / table talk findings** from the aborted earlier
  game (`7cccffc1…`): public history lagged during long turns; table talk did
  not exist in that setup. Both were fixed before/at the start of this game's
  second session; the full 260-message transcript is in `transcript.md`.
- **Pass-priority volume:** 906 actions total, of which 554 were `Priority` and
  134 `PassUntil`; the `pass_until` choice was used heavily after it landed
  mid-game (seq ~1080 onward).
- **Play-quality notes:**
  - NineTailsAo's Round 9 message claimed "29 flying power kills you this
    combat" but the visible board summed to 22; the first alpha left bent at 5
    (then 4 after Bloodstained Mire fetch).
  - megaz's planned block with 7/7 Universal Automaton was illegal (changeling
    ≠ flying).
  - bent's Lethal Scheme (Round 8) and Wild Magic Surge (Round 9) were both
    countered by ward {2} (Shadow Puppeteers / Roaming Throne), costing his
    best interaction.
