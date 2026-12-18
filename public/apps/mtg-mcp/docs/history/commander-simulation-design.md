# Agent Commander playtesting design

Status: draft design note. This is a working artifact, not the final contract.

## Goal

Give an agent a tight loop for improving a Commander deck:

1. Validate and save a deck revision.
2. Run a batch of complete Commander games against a known gauntlet.
3. Inspect outcomes, metrics, and individual game logs.
4. Propose a deck change and save it as a new revision.
5. Rerun under equivalent conditions and compare the revisions.

The agent is the analyst and deck builder. The application provides reliable game
execution, reproducible batches, and evidence it can inspect. Ironsmith remains the
authoritative rules engine.

Discord is deferred. The first useful product is a headless simulation environment,
then an MCP interface to that environment. Interactive piloting is useful for debugging
but is not required for the first deck-improvement loop.

## Scope

In scope for the first complete version:

- Commander deck revisions with validation and decklist ingestion.
- Four-player Commander games driven by deterministic policies.
- Seeded simulation batches against a configurable opponent gauntlet.
- Stateful simulation progress with optional concurrent game advancement.
- Player-specific views with hidden information removed.
- Typed game logs, outcome summaries, and per-game drilldown.
- A/B comparison of deck revisions under equivalent seeds and opponents.
- Token-efficient MCP tools for the deck → simulation → evidence → revision loop.

Explicitly out of scope for now:

- Discord.
- LLM-controlled opponents during normal game execution.
- Checkpointing, rewinding, and branching from arbitrary game states.
- Exhaustive Comprehensive Rules coverage.
- A general deck recommender built into the application.

## Domain model

- `CardCatalog`: Ironsmith card definitions loaded for a specific catalog version.
  Read-only.
- `Deck`: a named Commander deck.
- `DeckRevision`: an immutable, validated canonical list, commander, and source
  provenance. Every game references a revision, never a mutable deck or URL.
- `DeckImport`: raw text, canonical data, or a supported deck URL, normalized before
  a revision is created.
- `PolicyProfile`: a named, deterministic opponent behavior and its configuration.
- `GameSetup`: deck revisions, seat order, policies, and one seed.
- `GameSession`: one live game: Ironsmith state, controller assignments, current
  request, status, and event log.
- `Simulation`: a batch definition and its progress. It expands into games using the
  supplied seeds, decks, opponents, and seat layout.
- `GameRecord`: durable outcome, metrics, and full event log for one completed or
  aborted game.

Deck revisions are the unit of evaluation. A simulation result means "this revision
performed this way against this gauntlet with these policies and seeds," not "this deck
is strong."

## Architecture

Start as one Cargo package with a library and the MCP binary. There is no proven reason
to split crates yet. The important boundary is that the core does not depend on MCP or
Discord types.

```text
src/
├── main.rs          MCP stdio entry point
├── lib.rs
├── core/
│   ├── deck.rs
│   ├── game.rs
│   ├── view.rs
│   ├── log.rs
│   ├── policy.rs
│   ├── simulation.rs
│   └── store.rs
└── mcp.rs
```

The module split should follow the code once the Ironsmith integration is understood.

### Ironsmith baseline

A source check against Ironsmith `main` (2026-12-17) found the following. These reduce
design risk, but the Phase 0 spike still has to prove complete games end to end.

- **Commander is implemented in the engine.** Ironsmith exposes four-player Commander
  at 40 life, has a command zone, implements CR 903.8 commander tax, and applies the
  CR 704.6c 21-commander-damage loss rule with separate tracking per commander. Tests
  cover tax, damage, partners, and variant thresholds.
- **Decisions are already typed and suspendable.** `DecisionMaker` covers booleans,
  numbers, text, objects, options, mana payment, ordering, attackers/blockers,
  damage/counter distribution, colors, counters, partitions, proliferate, priority,
  and targets. `DecisionRouter` dispatches per player. `TurnRunner` /
  `execute_turn_with` can suspend on `ExecutionProgress::Pending` and restore the
  pre-turn checkpoint, which fits an application session and later interactive play.
- **Randomness is seedable.** `GameState::set_random_seed` drives a `ChaCha12Rng`
  rather than an unseedable OS RNG. The spike still needs to prove that a complete
  game is reproducible under the same seed and policy choices.
- **The engine has an internal full-game event history, but no durable log API.**
  `TurnStore.action_history` is a chronological, deduplicated sequence of typed
  `TurnEventRecord`s (event plus object/source snapshots) for the whole game. Today it
  is private; the public surface only exposes per-player filtering via
  `action_history_for_player`. Bounded UI effect/zone-transition feeds exist for
  animation, and Ironsmith's browser Game Log is UI status text, not this stream. A
  small public history iterator (and optionally an event observer at
  `record_turn_history_event`) would let the app consume the engine event stream
  directly instead of inferring events from state diffs.
- **Engine state must be owned, not shared.** `GameState` uses interior mutability
  and the engine has thread-local caches, so concurrent games cannot share a mutable
  instance. This does not require processes: each running game owns its engine state
  on the thread advancing it. If the spike shows the catalog is safely shareable,
  games can share it; otherwise each game loads its own.
- **Deck validation is not a clean native API.** Ironsmith has Commander setup
  validation and deck parsing, but the validation lives in the WASM match-setup layer
  and the list parser lives in the web UI. The application owns ingestion and needs a
  native validation path, either by extracting/upstreaming Ironsmith's checks or
  implementing Commander legality checks over its card definitions.

The boundaries that matter are:

- **Rules state belongs to Ironsmith.** The application does not keep a second copy
  of hands, boards, stack, or turn state. Player views are derived from Ironsmith
  through the session.
- **`GameSession` owns orchestration.** It maps controllers to seats, presents the
  current legal action or decision request, applies the chosen response through
  Ironsmith, logs what happened, and advances until a game ends or is aborted. For
  interactive play, the session is a state machine that pauses at a request and
  resumes when a response arrives.
- **Controllers are the only decision path.** A human/MCP player and a policy both
  answer the same request type using the same player view. Policies cannot see hidden
  information to choose an action.
- **Simulation is state with a driver.** A simulation owns its exact inputs, pending
  game setups, current game state, and completed or aborted results. A runtime driver
  advances that state; the task is only an executor, not the source of truth.
- **The store owns durable records, not live games.** Live sessions stay in memory.

### Game loop

A session repeatedly asks Ironsmith what it needs next.

1. Ironsmith exposes a legal action or suspends with a typed pending decision.
2. The session identifies the responsible controller and preserves the engine request.
3. That controller returns a response derived from its player view.
4. Ironsmith validates and applies the response.
5. The session harvests newly appended engine history records and continues.

A client never submits an engine type. MCP and interactive actions are opaque request
IDs mapped by the session to the current pending request. A stale or mismatched ID is
rejected, and Ironsmith validates the choice again before applying it.

For simulation, policy controllers answer synchronously and the loop runs to
completion. For an interactive game, the session stops at a human/MCP request and
resumes when the response arrives, using Ironsmith's suspended turn execution.
Responses are always checked by Ironsmith; the application never trusts a
client-supplied action.

A per-game step limit terminates pathological loops. An aborted game is recorded as
aborted with a reason, not as a loss or draw.

## Reproducibility and comparison

Every game has a seed. Ironsmith exposes deterministic RNG seeding
(`GameState::set_random_seed`), so the seed drives engine randomness; policy tie-breaking
uses its own deterministic seed derived from the game seed. The spike must still prove
that a full game reproduces from the same inputs.

A simulation records enough to identify its exact inputs:

- deck revision IDs for every seat,
- policy profiles and their configuration,
- seed list and seat assignment,
- engine/card catalog version.

A/B comparison uses the same opponent configuration and the same seed set for both
revisions, with seats rotated across seeds to reduce seat-order bias. A deck that only
wins from one seat should look different from one that wins anywhere.

A simulation is a state machine, not a collection of async tasks. Its state holds the
exact inputs, the queue of pending game setups, the currently running game if any, and
completed or aborted results. `run_simulation` creates that state and returns a
simulation ID; reading the simulation reads the state. A runtime driver can advance it
in the background so MCP is not blocked, but the driver is only an executor and holds
no authoritative state.

The driver can advance games sequentially, which is enough for a small batch and
matches an agent simply waiting on results. Configurable concurrency may advance
several independent games at once, but the state model does not depend on it. Each
game owns its seed, RNG, and policy state, so scheduling order and concurrency must not
change outcomes. Failures are domain outcomes: unsupported interactions, step-limit
exits, and engine errors produce `Aborted { reason }` and the simulation moves on. A
panic is a defensive boundary around one game step, not the normal failure model. If
the engine proves unsafe to advance concurrently inside one process, isolation can
change behind the driver without changing simulation state.

Unsupported or failed engine interactions are recorded explicitly. They do not silently
become ordinary losses, and the application does not fill in rules behavior Ironsmith
could not resolve.

## Evidence and metrics

The durable application log is the primary evidence, built primarily from Ironsmith's
full-game `action_history` rather than state diffing. The session harvests newly
appended `TurnEventRecord`s after each engine step and adds controller decisions,
policy reasons, and turn/phase context. Ironsmith keeps this history only in memory;
the app owns its persistence, presentation, and hidden-information filtering. Phase 0
should add or upstream a public full-history accessor; a per-player union via
`action_history_for_player` is only a fallback and may miss unattributed observations.
Aggregate metrics are derived from game records so the agent can move from a summary
to the games behind it.

Start with metrics that directly inform deck changes:

- wins, losses, draws, and aborts, split by opponent and seat,
- game length and turn of victory,
- mulligan frequency,
- lands played and missed land drops,
- commander cast turn,
- cards drawn, cast, and left uncast,
- interaction cast and its targets,
- policy decisions with the rule that selected them.

Additional metrics should wait until they have a clear use in analysis. Metrics are
clues, not conclusions; the agent should be able to inspect representative game logs
before recommending a change.

A policy logs why it selected an action. That makes automated play inspectable without
requiring an LLM in the game loop.

## Opponent policies

One controller interface serves both automated policies and later human/MCP play.
Policies are deterministic and configurable, and they receive only what the player
would know plus Ironsmith's legal choices.

The first integration needs one valid policy to finish games. Before the environment
is useful for evaluating decks, add a small contrasting gauntlet (for example generic
value, aggressive, and control) so results are not judged against a single behavior.
Combo and political policies can follow when the basic comparison loop works.

Policy strength is a known source of bias. Results should always name the policies and
configuration used.

## Persistence

Use one local SQLite database. A simple initial schema is enough:

- deck identities and immutable revisions,
- simulation records with their exact configuration and status,
- one row per game with setup references, outcome, metrics summary, and event log,
- policy profiles or embedded policy configuration snapshots.

Store each game's event log as JSON in its game row initially. Normalizing event tables
before the event shape settles would add migration work without improving the first
workflow. Live sessions are not persisted; crash recovery is not part of the initial
version. Replaying a game comes from its recorded setup and seed, not from assuming
Ironsmith snapshots are a persistence format.

## MCP surface

MCP is a thin adapter over the core. It exposes task-shaped tools rather than
Ironsmith types.

The first deck-improvement loop needs:

- importing, validating, saving, reading, and comparing deck revisions,
- starting a simulation and checking its status,
- reading a simulation summary and a specific game log.

Deck tools accept raw decklists in MTGO/Arena-style text, canonical deck data, and
supported deck URLs such as Moxfield or Archidekt. Import adapters resolve the input
once and save the normalized list plus provenance as a revision. Simulation never
fetches a URL; a later import failure cannot change an old revision. The exact set of
URL adapters is explicit, and unsupported sources return a clear validation error.

Keep MCP traffic small:

- Automated simulations run entirely inside the app; the agent is not sent individual
  decisions or game events.
- Status responses are compact progress counts. Completed results default to aggregate
  metrics and game IDs, not logs or boards.
- Logs are fetched per game with a cursor and filters for turn, seat, or event type.
  Default pages are bounded; full decision traces are opt-in.
- Notable games are referenced by ID so the agent can drill down instead of receiving
  a dump of the whole batch.

Interactive play can add game creation, player view, legal actions, taking an action,
and passing priority later.

## Phases

### Phase 0: Ironsmith integration spike

Blocking investigation, not application architecture. Source inspection answered some
questions; the spike must prove the rest through a complete game:

1. Prove a complete four-player Commander game, including opening hands/mulligans,
   command zone, commander tax, and commander damage.
2. Load and identify cards and decks from the native Rust catalog path.
3. Verify pending decision lifetimes and all typed choice paths, especially targets,
   modes, trigger ordering, replacement ordering, and mana payment.
4. Verify deterministic reproduction with a fixed seed and policy choices.
5. Expose or patch a public view of Ironsmith's full-game `action_history`, then
   prototype harvesting new records after each step. Decide which extra records
   (decisions, policy reasons, turn/phase context) the session adds.
6. Measure catalog load and game cost, and verify advancing multiple games in one
   process does not interfere. Check whether the read-only catalog can be shared.
7. Find the native deck-validation path between the app, engine, and WASM setup code.
8. Inspect cloning/restoration only enough to know whether replay can use snapshots;
   do not assume they are persistence.

Deliverable: a minimal executable or test that completes an automated four-player game,
plus a short findings note listing the real APIs and gaps. Do not design persistence or
MCP around assumed behavior before this exists.

### Phase 1: Headless game core

- Deck ingestion for raw MTGO/Arena-style text and the canonical format.
- Deck revisions and Commander validation.
- `GameSession` orchestration around Ironsmith using suspended turn execution.
- One deterministic policy controller and a complete game loop with typed outcomes.
- Player-specific views and a durable event log harvested from engine history.
- A single seeded game can be advanced to completion by a simulation driver.

Deliverable: the library runs complete automated Commander games with explicit
completion and abort reasons.

### Phase 2: Simulation and evidence

- Seeded batches with configurable game counts and opponent gauntlet.
- Simulation state machine with pending, running, completed, and aborted games.
- Background driver that reports progress and survives aborted games.
- Optional concurrent game advancement with configurable concurrency.
- SQLite storage for revisions, simulations, game summaries, and logs.
- Aggregate results and per-game drilldown.
- Paired A/B runs with seat rotation.

Deliverable: run the same deck revision or two revisions under equivalent conditions
and inspect the games behind the summary.

### Phase 3: MCP deck-improvement loop

- MCP stdio server over the core.
- Deck import adapters for raw text and the initial supported deck URLs.
- Deck revision, simulation, results, and log tools.
- Token-bounded responses, summary-first results, and paged/filtered logs.
- Agent workflow: import and validate baseline → simulate → inspect evidence → save
  improved revision → rerun → compare.

Deliverable: an agent can complete the full playtest-and-improve cycle without Discord
or human interaction.

### Phase 4: Interactive piloting and deeper debugging

- Game lifecycle, legal actions, actions, priority passing, and game log tools.
- An agent can pilot a deck interactively using the same controller interface.
- Reproduce a recorded game from its setup and seed.

### Deferred

- Discord as another client of the core.
- LLM-controlled opponents.
- Game state branching and rewind.
- Additional deck import providers beyond the initial supported URLs.

## Remaining questions for Phase 0

- Will a complete four-player Commander game finish correctly under policies, including
  opening hands and mulligans?
- How long does a pending decision request remain valid, and how should opaque MCP
  request IDs map to it across a suspended turn?
- Does the seed reproduce a complete game when concurrency and advancement order vary?
- Can Ironsmith upstream a public full-game action-history iterator or event observer?
  If not, is a tracked patch acceptable, and does per-player filtering miss any
  unattributed records?
- Can concurrent game sessions share one read-only card catalog, and what is the
  memory/CPU cost per concurrent game? Can a live `GameState` move between runtime
  threads, or must a session stay pinned to one thread?
- Should native Commander validation be extracted from Ironsmith's WASM setup layer,
  contributed upstream, or implemented in this app using its card definitions?
