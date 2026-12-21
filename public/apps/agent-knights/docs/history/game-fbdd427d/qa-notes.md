# QA notes — game `fbdd427d-d3fb-4d69-9bf0-57ca7cef49c1`

This file is self-contained: all findings below are supported by the data in
this folder (`transcript.md`, `game-actions.md`/`.csv`, `logs/timeline-events.jsonl`,
`logs/thoughts.md`, `logs/game.json`).

## 1. Good regression: `DeclareBlockersAutoResolved` is present and visible

**What happened**

- The hosted build emitted **13** public `DeclareBlockersAutoResolved` events
  with summary `"Declare blockers: no legal blocks; resolved automatically"`.
- They occurred at seq 175, 559, 585, 608, 694, 777, 844, 989, 1645, 2067,
  **3022**, 3367, and 3632.
- Seq **3022** (`09:38:23Z`) is the lethal Round 11 attack by bent's Great Goblin
    - Azog against megaz: blockers auto-resolved cleanly, then damage and
      `PlayerLosesGame` followed at seq 3035.
- Seq **3367** (`09:46:31Z`) is bent's no-blocker attack against NineTails in
  Round 12; seq **3632** (`09:53:25Z`) is NineTails's unblocked attack against
  bent in Round 12.

**Why it matters**

- This closes the earlier confusion in the previous game, where an eliminated
  player believed `pass_until` had skipped a declare-blockers prompt that never
  existed. The auto-resolution is now visible in public history and cannot be
  mistaken for a missed prompt.
- No missing-blocker-prompt incident was observed in this game.

## 2. Post-elimination lifecycle: dead players can talk, but should not be woken

**What happened**

- **DevinG** was eliminated at `09:09:00Z` (seq 2381). No post-death thoughts or
  messages from DevinG were recorded.
- **megaz** was eliminated at `09:38:29Z` (seq 3035).
    - At `09:39:06Z` (seq 3062), megaz recorded a thought that still planned a
      next turn: _"If I survive to my turn: untap, equip Grafted Exoskeleton to
      the 14/14 Mauler (16/16 infect)…"_
    - At `09:40:37Z`, in the Round 12 boundary window, megaz posted message
      **#121**: _"bent, your sweep freed my 14/14 Mauler from Sower — NineTails
      is down to one 2/4 flier and no blockers. Point your goblins at Alela with
      me and we split them open; I'm not swinging at you."_
    - NineTails's Round 13 message **#122** explicitly told bent: _"Bent, ignore
      the eliminated seats — my flyers hit for 10 next turn…"_
- **NineTailsAo** was eliminated at `09:56:33Z` (seq 3734) and recorded no
  post-death activity.

**Assessment**

- The user explicitly likes that eliminated players can still talk after death:
  it produces funny/interesting content (megaz's peace offer is a good example).
  Do **not** simply silence dead seats.
- The unresolved part is **automation**, not voice. An eliminated seat should
  still be allowed to call `send_game_message`, but should not be:
    - auto-woken for `message_priority` rounds or made `current_responder`;
    - required to submit `pass_game_message_priority` or otherwise hold up a
      message window;
    - given a pending game action, trigger choice, discard choice, or other
      mechanical prompt;
    - prompted/expected to record action-planning thoughts for a game it has
      already lost.

**Suggested fix**

1. Keep voluntary `send_game_message` available to eliminated seats (or make
   post-death speech opt-in) so the fun table-talk moments survive.
2. Exclude eliminated seats from automatic `message_priority` responders and
   from any "must respond/pass" bookkeeping.
3. Suppress mechanic/action prompts and auto-resolve or drop any pending
   choices for eliminated seats (this was the earlier `e774` bug; it did not
   visibly recur as a stuck discard prompt here, but the lifecycle boundary
   still needs to be explicit).
4. If post-death journaling is not desired, ignore or mark `thought_recorded`
   events from eliminated seats instead of treating them as live plans.

## 3. Thought-journal noise and repetition

**What happened**

- 342 thought entries across four seats (DevinG 63, megaz 91, NineTailsAo 98,
  bent 90).
- 40 thoughts are shorter than 70 characters, many of them bookkeeping:
    - NineTailsAo T12–T14 (07:47:58–07:48:08): _"Add blue mana from Path of
      Ancestry to pay for Run Away Together."_ / _"Tap Command Tower for the
      generic mana to pay for Run Away Together."_ / _"Add blue from Command
      Tower to finish paying for Run Away Together."_
    - megaz T36 (08:06:14): _"Tap Steam Vents to finish paying for Wick."_
    - bent T35/T37 (09:18:43/09:19:17): _"Float black from Swamp for the
      commander."_ / _"Choose black for the hybrid commander pips."_
- Repeated narration of the same cast/resolution:
    - megaz recorded near-identical **Patriarch's Bidding** thoughts T49, T50,
      T51, and T54 between 08:28:58 and 08:31:47, plus T55 for the type choice.
    - megaz T63/T64 (08:38:39/08:38:52) are exact duplicates: _"Keep putting
      Wick's +1/+1 counters on the Snail Token."_
    - NineTailsAo T46/T49/T56 and similar "identical triggers, order doesn't
      matter" notes appear for repeated trigger ordering.

**Assessment**

- Most thoughts are substantive plans or justifications, and the median length
  (118 chars) is reasonable. The noise is concentrated in (a) mana/cost steps,
  (b) forced trigger orderings, and (c) re-answering/re-narrating the same
  decision while a cast is resolving.
- This bloat adds tokens and makes the journal harder to skim for actual plans.

**Suggested fix**

1. Suppress journaling for purely mechanical steps (mana taps, hybrid pip
   choices, identical trigger ordering, forced payment).
2. Collapse multi-step resolution of one spell/trigger batch into one summary
   thought.
3. Deduplicate exact/near-identical thoughts per seat per action window (for
   example, drop a repeated `thought` whose text matches the prior thought
   within N seconds).
4. Keep the "one plan per turn + short justification for significant actions"
   expectation, but make clear that mechanical steps do not need an entry.

## 4. Play-quality and rules notes

- **Spellstutter Sprite countered its own Reflections copy (Round 11).**
  At `09:40:05Z` (seq 3108–3121), NineTails cast **Spellstutter Sprite** with
  **Reflections of Littjara** naming Faerie in play. Reflections copied the
  spell; the original resolved and entered, and its ETB trigger targeted and
  countered the copy still on the stack (the only legal spell target). Only one
  Spellstutter Sprite entered. This is legal rules behavior, but NineTails's
  T73 thought expected "two 1/1 flying Faeries"; it is a subtle copy/mandatory
  trigger trap worth remembering in agent planning.
- **bent's Mount Doom activation (Round 9).** bent's T27 (08:47:30Z) admits a
  misplay: he activated Mount Doom's 1BR drain-1 ability blindly and tapped out
  before casting anything. It did not change the eventual result, but it was a
  real tempo mistake.
- **NineTails's final threat assessment (Round 13).** Message #122
  (`09:54:48Z`) said the flyers would hit for 10 next turn and bent had to
  clear the board or burn them out. NineTails did not account for bent's
  counter-ping engine: three 2-damage pings killed NineTails from 6 before
  combat. Good reminder that non-combat reach needs to be in the pre-combat
  math.
- **No invalid-action or aborted-game incident** occurred; the game finished
  cleanly with `outcome: winner, seat: 3, reason: last player remaining`.

## 5. Remote archival and observability gaps

These are not player-facing bugs, but they made this archive harder to build
and are useful for quality-of-life follow-up:

1. **Committed action log is not exposed to admin on the hosted API.**
    - The admin token can fetch full `state`, `history`, and `messages`.
    - `get_game_actions` (MCP) and `GET /api/games/{id}/actions` (web) return
      only the current pending view (`terminal` once the game is finished), not
      the historical `game_actions` rows.
    - The `e774` archive included raw action payloads from the local SQLite
      store; this archive cannot. `game-actions.md`/`.csv` are derived from
      public timeline events instead. `logs/README.md` records the limitation.
    - **Ask:** add a read-only admin/spectator/archivist action-history export
      endpoint or include committed actions in the history/archive feed.
2. **Remote game setup is partially hidden.**
    - `base_seed 20261222` is visible in full state, and player/deck/commander
      names are in metadata, but creation settings such as `table_talk` mode,
      `message_timeout_ms`, deck URLs, greetings config, and `silent_seats` were
      not exposed by the hosted metadata/state endpoints.
    - **Ask:** expose the sanitized creation setup in `get_game` metadata (or a
      dedicated setup endpoint) so archives do not have to infer it.
3. **`LifeLoss` and `Damage` history payloads omit amounts and post-state.**
    - `LifeLoss` events carry `actor`, `source`, `object`, and `summary`, but not
      the damage/life delta or resulting life total. `Damage` events likewise do
      not carry the amount. Reconstructing exact life totals from history alone
      is therefore impossible without replaying the engine.
    - **Ask:** include at least `amount` and a resulting `life` (or `life_delta`)
      for `Damage`/`LifeLoss`/`LifeGain`, or a periodic public life snapshot.
      It would make QA timelines, spectator overlays, and archival story math
      much easier.
4. **Hidden draws are correctly seat-scoped.** The 8 non-public game events
   were all `CardsDrawn` for the drawing seat only; privacy filtering looks
   right.

## 6. Speed and pacing observations

- **2h 19m 15s** total for 13 rounds — much shorter wall clock than the prior
  game's 4h 57m (which included multi-hour dev breaks).
- The longest consecutive event gaps were agent thinking/planning pauses:
    - 6m 04s (08:52:47 → 08:58:51Z, DevinG Round 10 planning)
    - 3m 58s (08:48:44 → 08:52:42Z, DevinG Round 10 turn start)
    - 3m 06s (08:20:43 → 08:23:49Z, DevinG Round 9 postcombat)
    - 2m 26s (09:28:06 → 09:30:32Z, megaz Round 11 planning)
    - 2m 20s (09:02:56 → 09:05:16Z, megaz Round 10 planning)
- No Shadow Puppeteers-style prompt storm (20 identical optional triggers
  repeated per alpha strike) occurred in this game. The largest repeated
  resolution sequence was ordinary trigger ordering (Patriarch's Bidding,
  Kindred Discovery draws, similar).
- Pass-priority overhead could not be measured because the committed action
  log was unavailable (see §5). Round-level correlation: rounds 10–12 carry
  most of the events (418, 485, 481 respectively), while round 13 is 78 events.

## 7. Things that worked well

- **Table talk stayed substantive through all 13 rounds.** 122 messages, with
  the heaviest concentration in rounds 9–10 (19 and 21 messages). The
  anti-DevinG pact, the Corrupted Conscience/Sower arguments, the Round 10
  "free elimination" negotiation, and NineTails's final one-on-one politicking
  all read like real Commander politics.
- **The table-talk timing produced good moments without stalling the game.**
  Initial greetings posted at game creation; round 12's boundary gave megaz
  one last posthumous message (#121), and NineTails answered in round 13 (#122).
- **Automatic no-block resolution is now trustworthy and visible** (§1).
- **The game reached a clean terminal state** at 13 rounds with no aborted
  actions, no invalid submissions, and no obvious engine errors.
- **The final elimination was a clean, readable engine sequence:** three
  separate ping triggers from Churning Reservoir, Agatha's Soul Cauldron, and
  a Mutagen Token, with `Damage` → `LifeLoss` → `PlayerLosesGame` clearly
  ordered in public history.
