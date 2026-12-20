# zur-lab vs agent-knights

Comparison and performance notes. Written from source/docs inspection, not from running either
project.

Both are Commander MTG projects and even share the same playgroup (megaz / DevinG / bent), but
they are aimed at different problems.

## High-level

|              | **zur-lab**                                                           | **agent-knights**                                                                     |
| ------------ | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| What it is   | A batch evaluation harness for one Zur deck                           | A controller-driven Commander platform + recording/video pipeline                     |
| Goal         | Tune a deck ("Zur - Assimilation V2") by playing many games           | Let humans/AI agents actually play a game (with table talk, persistence, later video) |
| Stack        | Python 3.11 + Java patch + llama.cpp                                  | Rust workspace (11 implemented crates, ~18k LOC) + Ironsmith + MCP + SQLite           |
| Rules engine | **Forge 2.0.16** (Java, mature, full rules) via a 3-file source patch | **Ironsmith** (Rust, pinned git rev) behind an `EngineDriver` abstraction             |
| Who decides  | Bundled local LLM pilots (4 × Qwen3.5 9B by default)                  | **No built-in pilot** — external agents/humans over MCP with seat tokens              |

## Seat control — the biggest divergence

**zur-lab** wraps Forge with a thin Java shim (`lab/Local-Pod/LocalPilots.java`, 385 lines,
compiled by `build.py`). The pilots only answer a narrow, filtered menu: mulligan, land drop, up
to 6 main-phase actions (plus a patched-in "pilot extras" list), preferred defender, and Zur's
enchantment fetch. Everything else — priority, responses, targeting, costs, triggers, attackers,
blockers — is Forge's own AI. Each decision is asked twice with shuffled menus; disagreement falls
back to Forge's preferred candidate. Local deterministic logic handles mana assignment, knockout
lanes, and Reanimate life checks. Plans are advisory.

**agent-knights** exposes the full typed action surface (`GameActionPayload`: priority, Boolean,
Number, Text, Objects, Options, Targets, Attackers, Blockers, Distribution, Colors, Counters,
Partition, Proliferate, ManaPayment) through a transport-neutral handle API
(`GameService`/`SeatHandle`/`Viewer`). The design deliberately says "no batch simulation, no
built-in policy controller" (`docs/history/agent-knights-arch.md`). It auto-handles only the
trivial cases (unambiguous mana, pass-only priority, empty combat, single-option colors). Seats
are driven by whatever agent holds the seat JWT.

## Measured results vs tested infrastructure

zur-lab already has **measured data** (`lab/Local-Pod/Campaign-results.md`): 19–20 game campaigns,
seat rotation, Moxfield opponents, `Games.csv`/`Cards.csv`/`findings.json`, and analysis scripts.
It found and fixed a real bug (Forge's AI filter hid tutors/sweepers from the pilot menu), moving
Zur from 2/19 to 4/19 wins.

agent-knights has **no game results yet** — it has tested infrastructure instead: P0–P8 implemented
with heavy test suites (`p3_game` 906 lines, `p6_mcp` 777, `p8_resume` 538, `engine_bridge` 734,
`p5_store` 630, etc.), plus live QA notes (`docs/history/improvements.md`, game `e774…`) showing
~12 minutes for 3 rounds, 70% of it pass-priority round-trips. Producer/renderer/web crates are
1–3 line placeholders.

## Feature comparison

| Capability            | zur-lab                                       | agent-knights                                                                                               |
| --------------------- | --------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| Table talk / politics | None (no cross-seat messaging)                | Public message board + message-priority rounds (turn-order, deadline auto-pass)                             |
| Private notes         | None                                          | `ThoughtService` journal, seat-scoped, shared history timeline                                              |
| Seat privacy          | Separate OS processes; face-down/hands masked | JWT seat tokens + role-filtered `Viewer` (public/seat/spectator/admin); trust caveat: host holds all tokens |
| Persistence / resume  | Run-folder logs only                          | SQLite + deterministic replay/resume (`P8`, `resume_game`)                                                  |
| Live updates          | N/A (batch)                                   | Cursor-based `UpdateStream`, long-poll via MCP                                                              |
| Recording → video     | N/A                                           | Planned artifacts → producer → Blender/FFmpeg (stubs)                                                       |
| Validation            | Campaign reports + `analysis/*.py`            | Rust unit/integration/MCP-process tests + audit                                                             |

## How they relate

They are complementary, not competitors:

- **zur-lab** solves "play 20 games cheaply and tell me if this deck change helps." Strength: the
  mature Forge engine and a bundled pilot loop that runs unattended. Weakness: the pilot only sees
  a small Forge-filtered menu and there's no politics or memory.
- **agent-knights** solves "run a real, observable game with strong agents, table talk,
  resumability, and eventually produce content." Strength: service architecture and full decision
  surface. Weakness: no fast autonomous pilot, slow per decision (per its own QA), and Ironsmith is
  less battle-tested than Forge.

Cross-pollination options:

1. Use agent-knights as the data source for zur-lab's tuning loop — or port zur-lab's mechanical
   filters (mana assignment, knockout check, double-vote) as an optional local pilot for
   agent-knights so it can run unattended campaigns.
2. Port the "pass until phase/turn end" / only-wake-seats-on-meaningful-windows ideas from
   `improvements.md` — that's what Forge silently does, and zur-lab gets for free.
3. Compare engines on the same decks (Forge vs Ironsmith) using zur-lab's opponent snapshot before
   trusting Ironsmith for card-rules coverage.

---

## Why zur-lab is so much faster

Short version: **Forge plays most of the game itself and only asks a small local model a handful
of tiny questions**, while agent-knights asks a full agent to make essentially every decision in a
live, turn-by-turn loop and runs one game at a time.

### 1. Forge makes ~95% of the decisions in-process

The Java patch (`lab/Local-Pod/LocalPilots.java` + `build.py`) only intercepts five decision
points:

- mulligan keep/return
- land drop
- main-phase action
- preferred attack target
- Zur's enchantment fetch (plus a Ghen special case)

Everything else — priority passes, responses, targeting, mana payment, attackers, blockers,
triggers, sacrifice choices, combat math — stays inside Forge's own AI, in the same JVM. No
inference, no IPC, no round trip. The Java shim and Python talk over a single
`PILOT_REQUEST <base64>` line on stdout.

agent-knights' engine bridge (`crates/shared/agent-knights-mtg/src/engine.rs`) hands _every_
decision context to `self.ask(...)` → the seat agent. Its only auto-passes are:

- `decide_priority`: auto-pass **only when every legal action is `pass_priority` or
  `activate_mana_ability`** (L767–787)
- unambiguous mana plans, single-option colors, empty attacker/blocker declarations

Any held flash creature, activated ability, or legal-but-declined action wakes the seat
(`docs/history/improvements.md` shows NineTailsAo holding Spellstutter Sprite, megaz with Karn's
Bastion — so the guard rarely fires). The measured result: **107 `pass_priority` actions, 510 s of
732 s (70%) spent in empty-stack pass chains, ~4.8 s average per pass**.

### 2. Many "decisions" never reach a model in zur-lab

- `LocalPilots.ask()` returns `0` immediately when `options.size() < 2`.
- In hybrid mode (`hybrid.py`), `assess()` filters options mechanically (no-mana mulligan,
  immediate mana requirement, knockout lanes, Reanimate life risk). If fewer than 2 options
  survive, `choose()` returns `route='mechanical'` with **zero inference**.
- Duplicate menu labels short-circuit in `play()`.
- The advisory "plan" is cached in `pilot.memory` and only re-asked **every 8 table turns**.
- The double-vote only happens when ≥2 options survive; the two calls use the same prompt with a
  cyclic shift.

So a "game" has ~60 contested decisions (e.g. `Hybrid.md`: 65 decisions → 2 mechanical, ~39 model
agreements, 24 Forge tiebreaks) rather than ~134+ agent actions with multiple tool calls each.

### 3. Each call is tiny, local, and GPU-resident

`Pilot.rank()` in `pod.py` sends a compact prompt (seat + opponents + recentAttacks + advice +
projections + options) to a **local 9B GGUF fully offloaded** (`-ngl 99`), with `temperature: 0`,
`max_tokens: 6` (numeric) or a short name, thinking disabled, `cache_prompt: false`. One token
budget, no tools, no reasoning trace.

agent-knights' seat loop is a full agent turn per prompt: MCP tool call → update stream → seat-state
payload + submission template → model thinking → `submit_game_action`, plus required thought
journaling (~80–150 words per turn, ~40 per significant action) and optional table talk. The LLM
that plays is also a much heavier model than a quantized 9B. That's where the 4.8 s/pass comes from
— not the engine.

### 4. Parallel games and batched GPU vs one live game

`campaign.py` runs `--workers 5` games concurrently via `ThreadPoolExecutor`, one JVM per game
(`-XX:ActiveProcessorCount=4`), and the llama.cpp server each seat uses is started with
`-np slots=workers` (or a single shared server with `4 × workers` slots). The 9B server batches
requests across all in-flight games on one GPU. That's why a single game is ~4 min but 20 games
with 5 workers isn't 80 min.

agent-knights is a controller-driven service: one live game, seats serialize through engine
priority, update streams, and message rounds. The architecture doc explicitly lists "no batch
simulation" as a non-goal; there's no worker pool or cross-game batching.

### 5. Payload + architecture overhead per turn

- Forge: in-process method call → one stdout line → one short HTTP request. The state text is
  compact strings built in Java.
- agent-knights: MCP stdio framing → tokio decode → handle/token check → engine-thread oneshot →
  pending action with full `seat_state` + `submission_template` + `next_step` serialized to
  TOON/JSON → agent context. Every round trip carries a much larger view, which inflates prompt
  tokens even for a pass.

### Why the designs differ

This is largely intentional, not just an optimization gap:

- **zur-lab** is a deck-testing harness. Ceding most decisions to Forge and sampling strategic
  choices is cheap and reproducible; its own README lists the limit — the pilot only sees Forge's
  filtered menu (which hid tutors until the `pilotExtras` fix), and it has no table talk or memory.
- **agent-knights** is for full-agency, human/agent-driven games with politics, private thoughts,
  spectators, persistence, and later video. That requires per-decision model agency, which is
  expensive by construction.

`improvements.md` proposes precisely the changes that would narrow the gap (pass-until-phase/turn-end,
don't wake non-active seats on empty-stack steps, collapse identical priority windows, strip phantom
options from `choices_priority`, minimal pass payload, per-seat "chill policy"). Forge already does
the equivalent natively, which is the core of zur-lab's speed.
