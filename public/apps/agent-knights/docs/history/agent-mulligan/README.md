# Agent mulligans in games

Status: draft plan (no implementation yet). Part of the table-talk follow-up workstreams.

## Problem

Agents currently start every game with the seven cards they were dealt; there is no
mulligan decision in Agent Knights games, so a seat cannot ship a no-land or clunky
opening hand. We want agents (and knights-pod pilots) to get a real keep/mulligan
decision during pregame.

## Current state (what exists vs what is missing)

- Ironsmith declares `LegalAction::KeepOpeningHand` and `LegalAction::TakeMulligan`
  with labels ("Keep hand" / "Mulligan").
- Agent Knights already maps those to action kinds `keep_opening_hand` /
  `take_mulligan` (`crates/shared/agent-knights-mtg/src/decision.rs`), marks them
  `is_pregame_action` in `crates/shared/agent-knights-core/src/actions.rs`, and guards
  some priority-skip paths with `has_pregame`.
- `knights-pod/seat.py` already has an `opening()` handler that expects
  `keep_opening_hand` / `take_mulligan` priority actions (land-count heuristic + model
  vote plan).
- **The missing piece**: `build_game_state` in
  `crates/shared/agent-knights-mtg/src/engine/mod.rs` creates `GameState`, shuffles
  libraries, draws 7 cards, and jumps straight into the normal turn loop. There is no
  pregame mulligan coordinator in the engine loop. Ironsmith's mulligan state machine
  (`PregameStage::MulliganDecision` / `MulliganRedraws` / `BottomCards`) lives in the
  `ironsmith-wasm` front-end (`crates/ironsmith-wasm/src/wasm_game_impl/pregame.rs`),
  not in the headless engine that Agent Knights drives. So the `keep_opening_hand` /
  `take_mulligan` bridge mapping and knights-pod opening handler are effectively dead
  against the simulator today.
- Related gaps to fix alongside:
  - lazy-priority skip (`skip_lazy_priority_for` in
    `crates/shared/agent-knights-mtg/src/engine/bridge.rs`) only checks stack/active
    player and would auto-pass non-active seats if pregame actions are ever offered;
  - `next_step` / `pending_action_hints`
    (`crates/simulator/adapters/agent-knights-wire/src/agent.rs`) and the MCP handoff
    prompts do not explain mulligans or the bottoming step;
  - `PendingGameAction`/UI has no pregame framing.

## Design

### Pregame flow in the engine

Add a pregame mulligan coordinator at the start of the engine thread (before the
normal turn loop) in `agent-knights-mtg`, driven through the same bridge
decision/request channel so pending actions, deadlines, thoughts, action log, replay,
and resume all work normally.

- **Rules (Commander/London mulligan)**:
  - each seat draws 7; first mulligan is free, each later mulligan requires putting one
    card on the bottom of the library when keeping;
  - on keep with `n` mulligans taken, choose `max(0, n - 1)` cards from hand to put on
    the bottom (London rule); verify the exact Commander free-first-mulligan rule
    against the project's rules of record before coding.
- **Order**: deterministic seat order for v1 (e.g. starting seat clockwise, or seat
  order 0..N-1); decisions are sequential so the protocol stays simple and every
  decision is one pending action. Hidden hands stay seat-scoped.
- **Decision shapes**:
  - Keep/Mulligan: reuse `GameActionChoices::Priority` with the existing
    `keep_opening_hand` / `take_mulligan` kinds (labels "Keep hand" / "Mulligan"),
    keeping the existing bridge mapping and `knights-pod` handler working. Add explicit
    `next_step`/prompt text for pregame.
  - Bottoming: `GameActionChoices::Objects` with `min == max == cards_to_bottom`
    over the seat's hand (or `Options` if selection semantics fit better). Choosing
    cards and putting them on the library bottom must shuffle/order deterministically
    per London rule.
  - Opening-hand special actions (Leyline of Sanctity, Serum Powder, etc.) are out of
    scope for v1; note them as a follow-up (Ironsmith's wasm pregame handles them
    separately).
- **Metadata / state**: expose pregame in seat/public state (e.g. phase/status
  `pregame`/`mulligan` or a dedicated status), with public mulligan counts if that is
  desired; private hands remain seat-only. Emit history events for keep/mulligan
  (public counts; no hidden card identity unless already public).
- **Replay/resume compatibility**: mulligan decisions must be committed actions and
  replayed deterministically by the bridge. Gate the new pregame flow behind a
  simulator revision/setup flag (e.g. a new `SimulatorRevision` profile) so old
  persisted games and legacy action-log replays keep the old auto-keep behavior and
  still resume cleanly; new games default to real mulligans.
- **Lazy priority / auto-pass**: never skip or `pass_until` pregame actions. Ensure the
  lazy-skip hook checks for pregame actions (or that pregame runs outside the turn
  loop and bypasses the hook), and that auto-resolve/single-answer logic never
  auto-keeps or auto-mulligans.
- **Timeouts / disconnected seats**: pending game actions auto-resolve on `expires_at`
  today, so "never auto-keeps" needs an explicit rule or a disconnected seat could
  stall pregame forever. Pick and document one: no pregame deadline (rely on admin end
  or seat recovery), or a deterministic pregame default on expiry (recommended:
  auto-keep, then deterministic bottoming if needed — bottom highest-cost / excess
  lands by a fixed rule, or bottom the trailing cards in hand order). Apply the same
  rule in replay/tests.
- **Hidden-information leakage during bottoming**: a bottoming `Objects` payload
  commits real card object IDs into the action log/replay. Those IDs belong to the
  seat's hidden hand, so public/other-seat history, views, and any event payloads
  must not reveal which cards were bottomed (public state/history shows only the
  mulligan count; full/admin views may keep the commit for replay). Keep chooser
  prompts sized for a 7-card hand (short object list) and verify replays use the same
  IDs without exposing them to other seats/spectators.
- **Ordering with greetings**: `create_game_inner` currently calls `seed_greetings`
  right after `new_game` and before/around engine attach. Decide whether greetings are
  seeded before or after the pregame mulligan phase (greetings must not assume an
  opening hand shape) and pin the order in tests.

### Agent, MCP, and UI integration

- Update `next_step` / `pending_action_hints` / `submission_template` for
  `keep_opening_hand` / `take_mulligan` and the bottoming choice: explain keeping vs
  mulliganing, that the opening hand is in seat state, and how many cards to bottom.
- Update MCP handoff/seat prompt instructions to mention the opening-hand decision
  (record the opening hand shape thought; decide keep/mulligan).
- Mark keep/mulligan/bottoming as significant so journal thoughts are captured.
- Ensure `knights-pod`'s `opening()` paths work unchanged (keep/take kinds) and extend
  it to answer bottoming (e.g. bottom excess lands or highest-cost cards heuristically,
  keeping model vote where useful).
- Web UI: show a pregame banner/status on `PendingModal`/`SeatMat` when opening-hand
  or bottoming actions are pending; show public mulligan counts in metadata/history if
  chosen; spectators see only public information.
- Make sure dead `opening()` code is tested end-to-end (reveal whether it ever ran).

## Proposed PRs

1. **D1 — Pregame mulligan engine**: coordinator before the turn loop, London rules,
   keep/mulligan + bottoming decisions through the bridge, simulator revision/replay
   gating, history events, engine/bridge tests.
2. **D2 — Agent prompting + MCP + knights-pod**: `next_step`/templates, handoff prompt,
   lazy-priority fix, significant-thought capture, knights-pod bottoming heuristic,
   MCP integration tests.
3. **D3 — Web UI**: pregame banner/pending presentation, public mulligan status in
   history/state (if desired), tests.

## Test plan

- Bridge/engine: a pregame sequence where seat 0 mulligans once (free) and keeps → hand
  stays 7; seat 1 mulligans twice → bottoms 1 card and has 6; library/hand counts and
  deterministic replay match.
- No-dead-code regression: assert the first pending decision on a new game is the
  opening-hand keep/mulligan decision (and not a turn-1 priority window).
- Replay/resume: replay a log containing mulligan + bottoming actions produces the
  same hands; legacy revision/setup auto-keeps and resumes old games unchanged.
- Lazy priority: non-active seats still receive their pregame decisions; `pass_until`
  cannot skip pregame; auto-resolve never keeps.
- MCP/knights-pod: `get_game_actions` exposes keep/mulligan with clear next_step; a
  scripted client can take a mulligan and choose bottom cards.

## Open questions

- Confirm Commander rules variant: free first mulligan, then London bottoming? Any
  house rules?
- Pregame decision order (seat order vs starting player first) and whether mulligan
  counts are public.
- Scope of opening-hand special cards (Leyline/Serum Powder) — defer to a follow-up?
