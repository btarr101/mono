# Knights-Pod performance

How the Knights-Pod pilots (`knights-pod/`) and the engine were made fast enough for LLM campaigns. The pilots came from Zur Lab's Local-Pod, which ran the same campaigns on Forge.

Measured on a Ryzen 7 2700 with an RTX 3090 (Dec 2026). "Baseline" is the simulator built from PR 78 as it was. Each faster build was checked against the baseline: the same trace hash on the scripted bench, the same game events on the deterministic heuristic game, and the same history for the LLM game. With lazy menus, history events keep their order and content, but an event's `phase` label can differ: Agent Knights stamps a batch of events with its current phase when the batch is flushed, which happens when a seat is asked, and lazy seats are asked less often (16 of 1,953 labels in the heuristic game, 173 of 2,164 in the LLM game). `IRONSMITH_BOUND_AUDIT=1` re-ran the full payment planner on every new veto (117 confirmed, 0 wrong), and `IRONSMITH_RETAIN_CHECK=1` compared every retained derived state with a fresh recompute.

| Workload | Baseline | Now | Speedup |
|---|---|---|---|
| Scripted bench (`bench_game`, 300 decisions, seed 820001) | 749.7 s | 30.0 s | 25.0x |
| Heuristic game (`--no-llm --seed 820001`, 1,953 events) | 3,152 s | 104 s | 30.3x |
| LLM game, start to round 7 | 2,203 s | 83.5 s | 26.4x |
| LLM game, full (13 rounds) | did not finish within the 2,400 s clock | 319 s | more than 7.5x |
| Card compile in `create_game` | 76 s | about 30 s | 2.5x |

## On Agent Knights `main` (#79–#87)

The table above was measured on PR 78. Agent Knights `main` changed the game itself, so its games are not comparable move for move with PR 78 games:

- **Fewer prompts.** New games skip another player's empty-stack windows outside blockers and the end step, and skip an empty-stack prompt that matches the one the seat just passed in the same turn.
- **Bounded menus.** A menu proves each spell's payment with a fixed work budget. A spell whose proof doesn't finish in time is still offered, unproven.
- **Background creation and deadlines.** `create_game` returns at once; Knights-Pod polls `get_create_status` until the game is ready. Pending actions now expire after 120 s with a default answer; Knights-Pod passes `action_timeout_ms=0` so a slow model never gets an automatic move and games stay repeatable.

Checks on `main`:

- **Lazy menus** give the same game as without them: all 1,959 events of the heuristic game match, apart from 26 phase labels. That needed a narrower rule than on PR 78, because `main` remembers a seat's last empty-stack pass: lazy seats still go through the bridge in their own turn's empty-stack windows.
- **The Ironsmith patch does not give the same menus as stock `main`.** On the bench, the first difference is decision 45: megaz has three lands, and stock `main` offers The Lord of Pain, Valgavoth, Mogis and Blasphemous Act, none of which three mana can pay for, because their proofs run out of budget. With the patch, those proofs finish within the budget, so only the spells megaz can cast are offered. Stock `main` spends its decisions on casts it then has to cancel: in 300 decisions it plays 9 turns in 2,275 s (7.6 s per decision); with the patch the bench plays 24 turns in 43 s (143 ms per decision). `IRONSMITH_BOUND_AUDIT=1` confirmed all 129 vetoes on that bench (0 wrong) and `IRONSMITH_MEMO_AUDIT=1` found no cached answer that differed from a fresh plan.
- **Heuristic game:** 99 s for 42 turns (bent wins in round 11), the same 1,959 events on every run.
- **LLM game:** complete in 10 rounds (megaz wins), 275 decisions, about 104 s of engine and transport. Its 593 s total isn't comparable with the PR 78 game: another model server was sharing the GPU, and prefill ran at 636 tok/s instead of about 2,760.

Where the time went and what changed:

- **Stack size (5.6x on its own).** Ironsmith grows its stack with `stacker`. On the default stack, every deep payability check hit the red zone and allocated a fresh stack segment. The engine thread now gets 256 MiB (`ENGINE_STACK_SIZE` in `engine.rs`), and so do the catalog compile threads.
- **Parallel card compile.** `catalog.rs` compiles cards on every core in two passes. It keeps the same records and reports errors in catalog order.
- **Payment proofs.** Almost all remaining engine time was in Ironsmith asking "can this player pay for this?" for every card in hand and every activated ability, each time a menu is built. When the answer is no, the exact planner searches every order of mana activations, and each search step recomputes continuous effects. A single unaffordable `{6}{B}{B}` door in this game cost 350–780 s. `patches/ironsmith-payment-speedups.patch` adds cheap proofs that run first and fall back to the full planner whenever they can't decide:
  - A net-quantity bound: the most mana each source could add, color by color, including painlands and talismans, compared with the cost. It also runs when conditional sources (such as Tainted Field) or stateful costs rule out the existing inventory bound.
  - Per-object tap tracking: the engine records which permanents a derived value actually read the tapped state of, instead of one flag for the whole game. Tapping an unrelated land no longer forces a full recompute or turns off the planner's projection, merging and symmetry shortcuts.
- **Lazy menus.** A pilot reads its priority menu only in its own main phase with an empty stack, or when another player's spell or ability is on top of the stack; everywhere else it passes. Knights-Pod tells Agent Knights so (`lazy_priority_seats` in `create_game`, on unless `KNIGHTS_LAZY_PRIORITY=0`), and the engine passes for the seat in those windows without building the menu. On PR 78 that removed 527 of the LLM game's 896 decisions and every menu the engine used to build and then auto-pass. On `main` the engine skips only the windows where the pass can't change how later prompts are shown: another player's turn with an empty stack, and windows where the seat's own spell or ability is on top of the stack. The rule lives in `PriorityPassMemory::skip_lazy_priority` (`engine.rs`) and must stay in step with `SeatPilot._priority` (`knights-pod/seat.py`).
- **Cached payment proofs.** `check_mana_payment` keeps its answer for the same request in an unchanged payment world (Ironsmith's own payment-world fingerprint), so repeated questions within a menu and across windows are answered once. It keeps only definite answers. `IRONSMITH_MEMO_AUDIT=1` re-plans every hit and prints `MEMOAUDIT` on any disagreement; there were none on the bench, the heuristic game or the LLM game.
- **Transport and pilots.** Each seat long-polls `get_game_updates`, so the game loop wakes as soon as a decision is pending. The second vote of a decision reuses the first vote's prompt cache (`KNIGHTS_CACHE_PROMPT`, on by default), which saves about 150 ms per decision. MCP round trips take 0.3–0.7 ms and are not worth optimizing.

**Why the LLM game can't reach 50x.** To keep the same functionality, the same model must see the same prompts and give the same answers. The LLM game above made the same model decisions and the same game as earlier runs. The full game sends 374,049 prompt tokens through prefill and generates 2,732 tokens. The 3090's best measured rates for this model are 3,570 tok/s for prefill and 102 tok/s for decode. That gives a floor of 105 s + 27 s = 132 s of GPU time per game, against 164 s measured. Prefill is compute-bound, so batching doesn't raise the 3,570 tok/s. Running the two votes in parallel would also lose the prompt-cache reuse that keeps the second vote cheap.

Up to round 7, the pilots spent 59 s, nearly all of it in the model; at peak rates that would be about 47 s. A 50x speedup there means 2,203 s / 50 = 44 s for everything, so even an engine that took no time at all could not get there. The other 25 s to round 7 are engine and transport, mostly exact payability checks in the windows pilots do read, which the cheap bounds can't settle. That is the part left to optimize, but the LLM floor caps the whole game below 50x on this hardware.

Diagnostic variables, off by default: `IRONSMITH_PAY_TIERS=1` prints which proof settled each payment query, `IRONSMITH_BOUND_AUDIT=1` checks every net-quantity veto against the full planner, `IRONSMITH_RETAIN_CHECK=1` panics if retained derived state ever differs from a recompute, and `IRONSMITH_MEMO_AUDIT=1` re-plans every cached payment answer. `python knights-pod/replay.py knights-pod/runs/campaign-<ts>/<seed> --exe <build>` replays a finished game on any simulator build without the model, reports the slow steps and checks that the replayed history matches the original apart from phase labels. Each game records whether it ran with lazy menus (`lazy_priority` in `pod.json`), and the replay uses the same setting; `--lazy`/`--no-lazy` overrides it for older games.
