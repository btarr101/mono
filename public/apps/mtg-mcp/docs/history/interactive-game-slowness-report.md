# Interactive Game Slowness — Investigation Report

**Game:** `game_b46d5fb7-675a-4ecf-8118-d0147bccdcff`
**Scope:** 4 human seats, 52 engine turns (15 turn rotations), 837 recorded decisions, 3,574 log events
**Code inspected:** `public/apps/mtg-mcp` + `ironsmith-engine` at `63a6297` (git dependency in `public/apps/mtg-mcp/Cargo.toml`)
**Date:** 2026-12-18

This is a point-in-time investigation note, not official documentation. It records what we saw during the long four-player pod and where to look next.

---

## TL;DR

The slowdown was **not a deadlock**. It was **CPU-bound full-game replay** plus **expensive exact priority-menu analysis** in the engine, wrapped in an interactive layer that:

1. Has **no state checkpoints** — resuming re-runs the entire game from turn 1.
2. Builds full presentation views **even while replaying recorded decisions**.
3. Uses **exact (unbounded) priority analysis by default** and computes extra `presentation_actions` for every player in the pod.
4. Gives **coarse replay progress** (no turn/phase/heartbeat), an ETA based on a cumulative average, and a **30-second hard timeout** on action submission.
5. Uses coarse `Mutex`es around state/views/logs and rewrites the full decision blob on the game thread.

The biggest single win is likely **making replay/pre-recorded runs cheap** (skip presentation work + checkpoint state or record actions semantically) and **enabling bounded priority analysis with a proof budget** for appropriate seats. Before changing engine behavior, add per-turn and per-decision timing instrumentation to `mtg-mcp` — the interactive path currently logs none.

---

## What We Observed

| Measurement | Value |
|---|---:|
| Live game decisions recorded | 837 (`decisions_json` = 20,260 bytes) |
| Decision mix | Priority 542 (65%), ManaPayment 75, Objects 62, Attackers 51, Boolean 33, Targets 33, Options 18, Blockers 17, Colors 3, Partition 3 |
| Replay decisions in snapshot dump | 832 |
| Replay wall time | ~55 minutes (03:02 → 03:57) |
| Replay throughput | ~3.9 s per recorded decision average, ~99% of one CPU core |
| Events in full game | 3,574 |
| Heaviest turns by event count | turn 48: 247, turn 42: 159, turn 49: 140, turn 45: 127, turn 32: 122 |
| Cold card catalog load | 300 cards in ~13.6–14.2 s; compile sum ~12.5 s |
| Slowest single card compiles | Helm of the Ghastlord 880 ms, Necromancy 452 ms, Lim-Dûl's Vault 315 ms, Beseech the Mirror 288 ms |
| Progress/ETA behavior | 22/832 ETA 553 s → 55/832 ETA 234 s → 114/832 ETA 445 s → 822/832 ETA 41 s |

Symptoms during play and dump:

- Actions sometimes took long enough that the 30-second action-response timeout could fire.
- Resuming looked hung: progress only ticks once per **recorded decision**, so long trigger/priority resolution stretches look frozen; ETA swings wildly because it is a linear average since start.
- The interactive diagnostics log (`public/apps/mtg-mcp/data/mtg-mcp.log`) contained only catalog compile lines — **no per-turn timing, no decision timing, no engine perf**. The simulation path has turn timing (`run_prepared_game`), but the interactive path does not.
- There was a stale "stalled" fear: nothing in the static review suggests a lock deadlock; the long CPU-bound replay plus coarse progress explains the apparent stalls.

---

## Findings & Investigation Areas

### 1. Resume is a full from-scratch replay — no engine checkpoint

**Where:** `public/apps/mtg-mcp/src/core/interactive.rs`

- `resume_row` (L326–355) loads `setup_json` + `decisions_json`, updates status, and calls `spawn_game` with `Some(replay_decisions)`.
- `run_game_thread` (L796–859) calls `prepare_shared_commander_game` and then plays every turn from turn 1 via `execute_turn_with`.
- `InteractiveDecisionMaker::ask` (L885–916) pops from `replay: VecDeque<DecisionReply>` instead of waiting for a human.
- Only **decision replies** are persisted (`interactive_games.decisions_json`); there is no persisted `GameState`, `TriggerQueue`, `CombatState`, `TurnStore`, or RNG checkpoint.

**Impact:** Recovery time scales with the whole game (55 min for 832 decisions), single-core. Any crash/restart near the end pays the full cost again. Recovering the event log also requires replay because the interactive event log lives only in `GameShared.log` in memory (`collect_turn_events` appends in the game thread at end of each turn).

**Investigate:**

- Turn-boundary (or every N decisions) **state checkpoints**. `GameState` already uses copy-on-write/incremental containers (`cow.rs`, `incremental.rs`) and is `Clone`; check whether a compact snapshot serialization (or persisted snapshot blob) is feasible, including RNG and turn history needed for replay. Resume from checkpoint + replay only the tail.
- At minimum, persist log events incrementally per turn (append-only JSONL or table rows) so log recovery never depends on replay.
- Store checkpoints alongside decision history keyed by decision index, so the latest checkpoint is one replay tail away.
- Investigate whether policy seats are replay-deterministic if their decisions aren't recorded (this game was all-human; for mixed pods, policy calls must be deterministic or recorded too).

### 2. Engine priority/menu analysis is the likely dominant CPU cost

**Where:** ironsmith-engine @ `63a6297`

- `game_loop/turn_execution.rs` — `execute_turn_with` starts with `let before = (game.clone(), trigger_queue.clone(), combat.clone());` for rollback every turn.
- `game_state/turns_and_tracking.rs` — `try_next_turn_single_lane_with_extra_turn_override` also clones the whole state as a checkpoint (`let checkpoint = self.clone();`).
- `game_state/mana_and_permissions.rs::refresh_continuous_state_inner` — full refresh can clone state for a transaction checkpoint (`own_checkpoint.then(|| self.clone())`) and reruns static/replacement/cant effect discovery.
- `game_loop/priority_core.rs::analyze_priority_context`:
  - Exact legal action enumeration and payment proofs by default.
  - Dedupe is quadratic: `actions[..kept].contains(&actions[read])` and `if !actions.contains(&action)` per action.
  - When `!priority_analysis_bounded()`, it also computes `presentation_actions` for **every player in `game.priority_team_players()`** via `compute_actions_assuming_mana_for_presentation` — up to 4x extra full action analysis per priority step in a four-player pod.
- `advance_priority_with_backup` wraps every priority advance in loop-shortcut `DecisionCapture` recording machinery.

**Critical finding:** The engine already has explicit performance modes for this:

- `set_priority_analysis_bounded(bool)`
- `set_priority_analysis_bounded_proof_budget(units)`
- `set_priority_analysis_proven_offers_only(players)`
- `set_priority_analysis_deferred(bool)`

Comments in `priority_core.rs` describe bounded mode as: negative-only affordability bound, no payment search during menu, exact payment still enforced at the payment step, intended for callers that enumerate more menus than they act on (search/self-play), and used by WASM (`manabrew_compat.rs` sets bounded = true with a proof budget and proven-offers-only for bots) and `bench_playouts.rs`. **`mtg-mcp` never sets any of these flags** (only WASM, bench, and tests reference them).

**Caveat / constraint:** Recorded `DecisionReply::Priority(index)` is an index into the exact menu action list. Switching menu policy changes the offered action set/order and would break replay of old decision logs. Any move to bounded/deferred menus needs either:

- storing a stable semantic action (e.g. serialized `LegalAction` or a stable action id) instead of a menu index, or
- versioning replay/compat handling for old logs.

**Also:** the engine has built-in instrumentation mtg-mcp does not consume:

- `last_priority_advance_perf()` → `PriorityAdvancePerfMetrics` (SA/trigger/replacement timing, `compute_legal_actions_ms`, `compute_legal_actions_detail`, commander action timings, action counts).
- `perf::take_work_counts()` → `Work` counters: game clones, static/replacement regenerations, batch/single characteristic calculations, full/fixed-point refreshes, snapshot builds, transactions, menus.
- Env probes: `IRONSMITH_COW_PROBE=1` (COW copy report by call site), `IRONSMITH_PAY_TIERS=1` (payment tier decline reasons).

**Investigate first:** wire these counters into interactive diagnostics for a few turns to confirm how much replay time is priority-menu analysis vs trigger resolution vs state cloning/continuous refresh. Then:

- Replace quadratic `contains` dedupe with a `HashSet`/sorted canonical key.
- Avoid computing `presentation_actions` when the consumer only renders `DecisionView::priority` (mtg-mcp uses `actions` + labels; does it ever use `presentation_actions`? Confirm).
- Prototype bounded menu + proof budget on a fresh game/self-play; compare decisions/turn time and replay determinism (record semantic actions first if adopting).
- Audit `PriorityAdvancePerfMetrics` on late-game turns with lots of mana/lands (e.g., Urborg making every land a Swamp, multiple treasures) — those multiply mana-activation and payment search paths.

### 3. Replay builds full presentation views it immediately discards

**Where:** `public/apps/mtg-mcp/src/core/interactive.rs`

In every `decide_*` method, the `DecisionView` is constructed **eagerly as an argument** before `ask()` checks whether it is replaying:

```rust
// e.g. decide_priority (L1097), decide_targets (L1107), decide_mana_payment (L973)...
match self.ask(game, ctx.player, DecisionView::priority(game, ctx)) { ... }
```

Rust evaluates `DecisionView::priority(game, ctx)` before entering `ask`. Inside `ask` (L891), if there is a replay reply, it pops and returns immediately. So replay spends time building:

- `DecisionView::priority`: maps every action through `iter_with_labels()` (labels for all offered casts/abilities/land plays).
- `DecisionView::select_objects`/`targets`/`options`/`attackers`/`blockers`/`mana_payment`: copies candidate names, target requirement lists, mana activation steps, warnings, etc.
- `decide_priority` also runs `ctx.actions.iter().all(is_trivial_priority_action)` before asking; cheap relative to view building but still per priority.

With 542 priority decisions and 295 other decisions in this game, this is pure wasted work during replay (and during automated testing).

**Investigate/fix:**

- Change `ask` to take a lazy constructor (closure) or decision descriptor; check replay queue first, then build `DecisionView` only when actually publishing a pending decision.
- During replay, validate only what is needed to apply the reply (e.g., priority index bounds, target count/kind), not presentation labels/names/strings.
- For live games, similarly avoid rebuilding expensive candidate views on every poll — see finding 4.

### 4. Live path view building and locking adds latency and contention

**Where:** `public/apps/mtg-mcp/src/core/interactive.rs`, `view.rs`

- `publish_pending` (L701–725) calls `build_views(game, &self.seats)` for **all seats** before acquiring the state lock and bumping the version watched by `dispatch_reply`.
- `build_seat_game_view` (`view.rs` L80+) walks battlefield, exile, graveyards, command zones, and the viewer's hand; for every battlefield object it calls `game.current_power` / `game.current_toughness`, formats mana pips/type lines, and allocates fresh strings/vectors. Redaction checks `is_face_down`/controller per object. This runs for every decision and every seat.
- `dispatch_reply` (L546–585) waits on a watch channel for the next state version, so the submitting client's HTTP/MCP response includes engine resolution + next pending publication + all-seat view building.
- `dispatch_reply` has a **hard 30-second timeout** (L577); on expiry it returns an error telling the caller to poll, even though the reply was accepted and the game is still resolving. This makes healthy slow turns look like failures and invites retries.
- `get_game`, `get_legal_actions`, `get_game_view`, `log_page` take `state.lock()` and clone large structures (`pending.clone()` clones the full pending decision/action lists; views clone whole `SeatGameView`) **while holding the lock**.
- `log_page` (L526–544) takes `log.lock()` then `state.lock()`; other paths take them separately. No inversion found today, but it is a fragile lock order worth avoiding.

**About `Mutex` vs `RwLock`** (the earlier question):

- `InteractiveGames.games: Mutex<HashMap<String, InteractiveGame>>` (L150) is a global exclusive lock for read-mostly lookups (`get`, `list`, tool dispatch). A `RwLock<HashMap>` (or `DashMap`/sharded map) removes contention on reads.
- `GameShared.state: Mutex<InteractiveGameState>` (L172) is read by every poll and written per decision. `RwLock` alone helps only if readers don't clone huge payloads while holding the lock. Better: store immutable snapshots behind `Arc` (e.g. `Arc<InteractiveGameState>` swapped under a short write lock or `arc-swap`), and clone only `Arc`s on read; serve `PendingDecisionView`/views as `Arc<...>`.
- `GameShared.log: Mutex<Vec<LogEvent>>` (L173) is written once per turn and read in pages. Use chunked/append-only storage or `RwLock<Arc<Vec<...>>>` chunks so page copies don't block the game thread and vice versa.

**Investigate/fix:**

- Build only the requesting seat's view lazily, or build a canonical object view once per object and redact/share per viewer.
- Don't make `take_action`/`submit_decision` block on full view publication; return an acknowledgment (`accepted`, request id, current status) and let the caller poll, or keep waiting but return a structured "still resolving" status instead of an error at 30 s.
- Keep lock scopes minimal; never clone big structs under lock.

### 5. Decision persistence blocks the game thread and rewrites the whole history

**Where:** `public/apps/mtg-mcp/src/core/interactive.rs` (`persist_decisions` L660–671, `commit_pending_reply` L877–883, `ask` L897), `core/store.rs` (`save_interactive_decisions` L266–275)

- After a human reply, `pending_commit` holds it; it is only pushed to `committed` and persisted on the **next** `ask()` (or at finish), not immediately. Crash right after a reply loses that reply; resume would re-ask it.
- Each save serializes the **entire** `committed` vector (`serde_json::to_string(decisions)`) and executes a full-row `UPDATE` of `decisions_json` from the game thread via `block_on_store` (which uses `block_in_place` + `runtime.block_on` on multithread runtime). Cost is O(n²) total serialization/bytes written over a game and adds disk I/O latency to the game thread.
- Current DB size at game end is small (837 decisions → 20 KB), so this likely wasn't the 55-minute culprit, but it is a durability/latency hazard as decision histories and payload sizes grow (mana payments/targets can be large).
- SQLite settings are reasonable (`WAL`, `busy_timeout = 5s`, pool max 5 in `store.rs` L84–95); no `synchronous` pragma is set. Multiple game threads all writing can hit the busy timeout under load.

**Investigate/fix:**

- Persist decisions incrementally: append `(game_id, seq, reply_json, created_at)` rows or append to a per-game JSONL/WAL file; update a small `decision_count`/`updated_at` on the game row.
- Persist immediately when a reply is received; move writes to a dedicated writer task/channel so the engine thread never blocks on SQLite.
- Keep periodic full snapshots only if needed for compaction/export.
- Benchmark local SQLite write latency; consider `synchronous=NORMAL` with WAL for this workload.

### 6. Resume job progress, ETA, and coarse progress reporting

**Where:** `interactive.rs` `resume_job_view` (L285–324), `set_replay_progress` (L673–678)

- `replay_progress` only stores `done`. `set_replay_progress` is called once per consumed reply in `ask` (L893). During long resolution stretches (many triggers, priority steps, combat, mana payment planning), `replayed` stays flat — looks like a stall.
- ETA formula: `elapsed_secs * remaining / replayed` — cumulative average since start, sensitive to early slow/fast decisions; observed swings from 553 s to 234 s back to 445 s to 41 s.
- No current turn / active player / phase / last decision kind / last activity timestamp in `ResumeGameJobView`.
- `get_resume_job` locks `resume_jobs` then `state` on every poll; pollers every 1.5 s from the dump script were fine, but multiple clients would add contention.

**Investigate/fix:**

- Track replay progress in units meaningful to users: turn number, turn rotation, phase/step, decisions replayed/total, events collected, plus current active decision kind.
- Rolling-window ETA (last N decisions) and an `updated_at`/heartbeat.
- Consider periodic progress emission during resolution (e.g., per priority step) via a lightweight counter, not only per recorded decision.
- Return a `ResumeGameJobView` that includes `last_activity_ms` so clients can distinguish "working" from "hung".

### 7. Card catalog cold-start and compile costs, plus blocking locks

**Where:** `public/apps/mtg-mcp/src/core/card_catalog.rs`, `core/game.rs`, `core/app.rs`, `core/diagnostics.rs`

- `public/apps/mtg-mcp/data/cards.json` is ~203 MB (211,856,433 bytes).
- `ensure_cards` (L57–123) opens and streams the whole JSON array through serde into `serde_json::Value` per card record just to find the requested names. Cold start of a 300-card pod session logged:
  - `catalog: loaded 300 requested cards in 13629 ms` (live DB log) / `14189 ms` (snapshot replay log).
  - Sum of per-card compile times for that load: ~12.5 s across 299 logged compiles — **compilation dominates**, not file scanning, but both happen cold on every new process.
  - Outliers: Helm of the Ghastlord 880 ms, Necromancy 452 ms, Lim-Dûl's Vault 315 ms, Beseech the Mirror 288 ms, Ludevic/Olag 278 ms, Winter Orb 260 ms, Dance of the Dead 233 ms, Bolas's Citadel 230 ms, Birthing Ritual 196 ms, Animate Dead 189 ms.
- `prepare_shared_commander_game` (game.rs L110–117) always takes `catalog.write()` to call `ensure_cards`, even if nothing is missing; `validate_deck` (app.rs L101–105) also takes `catalog.write()`. Card catalog can't be shared concurrently during load/validation.
- `Diagnostics::log` (diagnostics.rs L31–40) locks a file Mutex per line; the catalog logs two lines per card plus timing.
- `AppState::get_diagnostics_log` (app.rs L222–242) reads the entire diagnostics log file into a `String`, splits all lines, filters, then keeps the tail — O(file size) per call. The log is currently ~142 KB but grows with compile output and any future tracing; a UI polling it would get slower over time (the earlier request for a log-viewing tool makes this relevant).
- `resume_games` (app.rs L88–90 → interactive.rs L244–258) runs at startup and spawns replay for every `running`/`stalled` interactive game; multiple replay threads would compete for CPU and each cold-loads cards if the process just started.

**Investigate/fix:**

- Cache compiled card definitions keyed by card name/content hash (serialized binary/cache dir or SQLite table), invalidated when `cards.json` changes.
- Avoid parsing 203 MB into `Value`; build an index once (name → byte offset / per-card shard) or keep a compact prebuilt index artifact.
- Two-phase catalog access: check under read lock; acquire write lock only for missing cards; make `ensure_cards` not require `&mut self` when everything is present.
- `get_diagnostics_log`: tail the file by byte offset/seek from end (or maintain a ring buffer) instead of reading/splitting the whole file; support incremental cursor.
- Expose catalog compile progress/status (pending/compiling/done, per-card timings, failures) as a tool — the user explicitly asked for this kind of introspection.
- Consider limiting concurrent auto-resume replays or making auto-resume lazy/paced.

### 8. Observability gaps

- `run_prepared_game` (simulation path, game.rs L153–173) logs per-turn diagnostics: turn, active player, outcome, duration ms, event count, final summary. **`run_game_thread` (interactive path) has no equivalent** — despite `interactive.rs` importing nothing from `Diagnostics` for game progress. Confirm by checking `public/apps/mtg-mcp/data/mtg-mcp.log`: only `catalog:` lines exist from the live game.
- No per-decision timing or turn durations are stored in the DB or exposed in an API.
- No engine perf counters are exported.
- The interactive event log is in-memory only (see finding 1); our post-game dump had to replay 832 decisions to recover 3,406 of 3,574 events (the remaining 168 events came from the live server's page read). Persisting logs incrementally would have avoided that.

**Investigate/fix:**

- Add turn/decision timing + counters to interactive diagnostics: turn, active seat, wall time, decision count, event count, replay index, and (when replaying) cumulative time.
- Log `last_priority_advance_perf()` samples (throttled, e.g., every N priority steps or above a threshold) including `compute_legal_actions_ms`, action counts, SA/trigger ms.
- Periodically log `take_work_counts()` deltas (game clones, refresh full/fixed-point, menu computations) to identify late-game scaling; enable `IRONSMITH_COW_PROBE=1` in a one-off profiling run.
- Rotate/cap diagnostics log; don't read whole file per tool call.

---

## Hypotheses To Test Next (in order)

1. **Instrument and measure** one replay with per-turn timing and `take_work_counts()` + `last_priority_advance_perf()` deltas. Is the 55 min dominated by priority menu computation, trigger resolution, continuous-state refresh, or state cloning? (Strong suspicion: priority menu + continuous refresh/clones in late-game states.)
2. **Skip presentation work during replay** (lazy `DecisionView` construction). This is low-risk and should cut replay time without changing semantics; measure the difference.
3. **Prototype bounded priority analysis** on fresh games (matching WASM config: bounded + proof budget + proven-offers-only for policy seats), after deciding how to store semantic actions rather than menu indexes. Measure both speed and any behavioral/validity differences.
4. **Optimize `analyze_priority_context`**: HashSet dedupe; eliminate `presentation_actions` computation for consumers that don't use it; check whether `priority_menu_actions`/`compute_commander_actions` are repeatedly scanning all permanents/mana sources.
5. **Check state-clone and refresh costs**: COW probe counts per call site; whether `execute_turn_with`'s full `game.clone()` rollback and `refresh_continuous_state` checkpoints scale with deep graveyards/histories; whether `TurnStore`/event history grows inside the cloned state.
6. **Add checkpointing or incremental log persistence** so resume doesn't need full replay; measure cold-start vs warm replay.
7. **Harden persistence/API**: append-only decision writes off the game thread, immediate reply persistence, non-blocking action acknowledgment or longer/async timeout, `Arc` snapshots + `RwLock`/sharded maps, finer resume progress/ETA.
8. **Card catalog caching/indexing** to cut 13–14 s cold load per process and unblock `catalog.write()` contention; fix O(file size) diagnostics reads.

---

## Quick Reproduction Notes

- Replay dump used `resume_game` → poll `get_resume_job` → paginate `get_game_log` (1000/page). Progress line format: `('replaying', done, total) eta N`.
- Snapshot DB at `commander-pod-game/commander-pod-game-snapshot.sqlite3`; full log at `commander-pod-game/commander-pod-game-log.json`.
- Engine dep is `ironsmith-runtime` from `https://github.com/Chiplis/ironsmith.git` rev `63a6297fb717e5f2516fe165aa4188d402482c3a`; inspected checkout path on this machine: `~/.cargo/git/checkouts/ironsmith-ba7d4c0edd635e68/63a6297`.
- Timing claims above are from wall clock of the dump process, `/tmp/dump_log.out` progress lines, `public/apps/mtg-mcp/data/mtg-mcp.log` catalog lines, and the persisted `decisions_json` in the snapshot DB.

---

## Files Referenced

- `public/apps/mtg-mcp/src/core/interactive.rs`
- `public/apps/mtg-mcp/src/core/game.rs`
- `public/apps/mtg-mcp/src/core/view.rs`
- `public/apps/mtg-mcp/src/core/decision.rs`
- `public/apps/mtg-mcp/src/core/card_catalog.rs`
- `public/apps/mtg-mcp/src/core/store.rs`
- `public/apps/mtg-mcp/src/core/app.rs`
- `public/apps/mtg-mcp/src/core/diagnostics.rs`
- `public/apps/mtg-mcp/src/core/simulation.rs`
- `ironsmith-engine`: `game_loop/priority_core.rs`, `game_loop/turn_execution.rs`, `game_state/turns_and_tracking.rs`, `game_state/mana_and_permissions.rs`, `perf.rs`, `decision/legal_actions.rs`, `decision/mana.rs`, `game_loop/priority_mana.rs`
- `ironsmith-wasm/src/wasm_game_impl/manabrew_compat.rs` (existing bounded/deferred priority usage pattern)
