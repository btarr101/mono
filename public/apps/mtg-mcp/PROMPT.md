# Project: Commander AI

## Objective

Build a Rust-based Magic: The Gathering Commander simulation environment designed to work with AI coding and conversational agents through MCP, with a Discord bot as a human-facing interface.

The primary use case is to let an AI assistant:

1. Build and modify Commander decks.
2. Simulate those decks against other Commander decks.
3. Play games using actual game rules and meaningful strategic decisions.
4. Analyze simulation results to identify weaknesses and opportunities.
5. Recommend deck improvements and rerun simulations to evaluate them.

This should be a practical, extensible playtesting environment, not merely a deck evaluator or goldfishing simulator.

## Core technology

- **Language:** Rust.
- **Rules engine:** [Ironsmith](https://github.com/Chiplis/ironsmith).
- **AI integration:** Model Context Protocol (MCP).
- **Human interface:** Discord bot.
- **Persistence:** Prefer SQLite initially.
- **Deployment:** Prefer a single application process with minimal infrastructure.

Use Ironsmith as the underlying rules engine rather than reimplementing Magic rules.

Before implementing the integration, inspect the current Ironsmith APIs, examples, and tests. In particular, investigate:

- `GameState`
- `GameSession`
- `CardRegistry`
- `PriorityLoopState`
- `TriggerQueue`
- `compute_legal_actions`
- `apply_priority_response`
- `DecisionMaker`

Do not assume that `GameSession` provides complete game orchestration. Build an application-level session manager where necessary.

## Architecture

Organize the project into distinct responsibilities.

### 1. Commander Core

The central application library. It should be independent of MCP and Discord.

Responsibilities:

- Manage active games and their lifecycles.
- Integrate with Ironsmith.
- Manage players and their controllers.
- Track pending decisions and priority.
- Provide player-specific game views.
- Record game history and events.
- Manage decklists and Commander configurations.
- Run automated simulations.
- Coordinate opponent AI policies.

Potential structure:

```text
crates/
├── commander-core/
│   ├── game_manager.rs
│   ├── game_session.rs
│   ├── game_player.rs
│   ├── player_view.rs
│   ├── game_history.rs
│   ├── deck.rs
│   ├── opponent_policy.rs
│   └── simulation.rs
├── commander-mcp/
│   └── tools.rs
└── commander-discord/
    ├── commands.rs
    ├── interactions.rs
    └── messages.rs
```

Adjust this structure as implementation requirements become clearer.

### 2. MCP Interface

Expose high-level gameplay and deck-building operations.

Do not expose Ironsmith's internal Rust types directly through MCP. The application core should provide a stable abstraction.

#### Game lifecycle

- `create_game`
    - Create a Commander game from decklists and game settings.
- `start_game`
    - Initialize the game, handle opening hands and mulligans, and begin play.
- `get_game`
    - Retrieve game status, turn, phase, active player and other metadata.
- `list_games`
    - List active games.
- `end_game`
    - End or abandon a game.

#### Gameplay

- `get_game_view`
    - Return a player-specific view of the current game.
    - Respect hidden information.
- `get_legal_actions`
    - Return actions currently available to a player.
- `take_action`
    - Execute a legal action.
- `submit_decision`
    - Submit required choices such as targets, modes, ordering and replacement effects.
- `pass_priority`
    - Pass priority.
- `get_game_log`
    - Retrieve game history.

Actions must be validated by the rules engine. Never trust an AI client to submit a legal action.

#### Deck management

- `validate_deck`
    - Check deck configuration and Commander legality.
- `get_deck`
    - Retrieve a decklist.
- `save_deck`
    - Save a deck or deck revision.
- `compare_decks`
    - Compare two versions of a deck.

#### Simulation and analysis

- `run_simulation`
    - Run a batch of games against specified opponents and configurations.
    - Return a simulation ID rather than requiring a long-running MCP request.
- `get_simulation`
    - Retrieve simulation status and results.
- `analyze_deck_performance`
    - Analyze results and identify weaknesses.
- `compare_simulations`
    - Compare different deck configurations or strategies.

Simulation runs should support configurable game counts, opponent configurations, random seeds and deck versions.

### 3. Discord Bot

Discord should be another client of Commander Core, not a separate implementation of game logic.

Support:

- Importing and managing decklists.
- Creating Commander games.
- Joining games.
- Viewing game status and board state.
- Viewing private hands through ephemeral interactions or direct messages.
- Playing cards and activating abilities.
- Making required game decisions.
- Viewing game history.
- Starting automated playtests.
- Viewing simulation results.

Use Discord buttons, select menus and slash commands where appropriate.

Game events should be published to the relevant Discord channel as the game progresses.

Keep hidden information private. A player must never see another player's hand or other concealed information.

## Opponent AI

Support multiple player controllers:

- Human-controlled players.
- Automated AI-controlled players.

Initially implement deterministic, configurable opponent policies rather than depending on an LLM for every decision.

Potential policies:

- Aggressive.
- Control.
- Combo.
- Value/ramp.
- Political/multiplayer-aware.

The AI should make decisions using the legal actions and information available to its player.

The architecture should eventually allow LLM-driven opponents, but game execution must not depend on an LLM being available.

## Simulation Requirements

Simulation is a central feature, not an afterthought.

A simulation should:

1. Load specified deck versions.
2. Initialize a Commander game.
3. Assign player controllers.
4. Execute games until a winner or termination condition is reached.
5. Record game outcomes and relevant statistics.
6. Repeat across configurable seeds.
7. Produce aggregate results.

Track at least:

- Win rate.
- Average game length.
- Average turn of victory.
- Mulligan frequency.
- Land drop consistency.
- Mana utilization.
- Commander cast turn.
- Interaction efficiency.
- Card usage frequency.
- Dead card frequency.
- Combo assembly frequency.
- Matchup win rate.

Where possible, retain detailed game histories so the AI can explain why a deck performed well or poorly.

Support controlled comparisons: when comparing two deck versions, use equivalent opponent configurations and reproducible random seeds where feasible.

## Game State and Persistence

Separate:

1. Live game state.
2. Game event history.
3. Persistent game metadata and simulation results.

Investigate Ironsmith's cloning, serialization and restoration capabilities before designing checkpoint functionality around them.

Eventually support:

- Saving and resuming games.
- Replaying completed games.
- Inspecting previous decisions.
- Branching from a previous game state to test alternative decisions.
- Reproducing simulations with the same initial conditions.

Do not assume Ironsmith's object snapshot functionality is equivalent to full-game persistence.

## Rules and Accuracy

Use Ironsmith as the authoritative rules engine.

Gameplay correctness matters because inaccurate simulations can produce misleading deck-building recommendations. However, the goal is a practical playtesting environment, not a formally verified implementation of every obscure Comprehensive Rules interaction.

Prioritize:

- Normal casting and spell resolution.
- Mana costs and payment.
- Priority and the stack.
- Combat.
- Triggers.
- State-based actions.
- Commander-specific rules.
- Replacement and prevention effects.
- Continuous effects and layers.
- Multiplayer interactions.

When an interaction is unsupported or behaves unexpectedly:

- Report it in the game history.
- Preserve enough information to investigate it.
- Avoid silently pretending the interaction was handled correctly.
- Continue the simulation where reasonably safe.
- Clearly distinguish unsupported behavior from normal game outcomes.

Do not invent rules behavior in the application layer when Ironsmith cannot resolve an interaction.

## Implementation Priorities

Work incrementally. Avoid implementing the entire system before validating the core integration.

### Phase 1: Ironsmith integration

- Inspect the current engine APIs.
- Create a minimal Rust application using Ironsmith.
- Load card definitions from a catalog.
- Construct a game with multiple players.
- Initialize decks and opening hands.
- Advance turns and priority.
- Execute legal actions.
- Handle pending decisions.
- Determine game completion and winners.

Deliverable: A basic executable that can run a complete automated game.

### Phase 2: Commander Core

- Implement managed game sessions.
- Add human and AI player controllers.
- Add player-specific game views.
- Add event history.
- Add deck import and validation.
- Add configurable opponent policies.

Deliverable: A reusable Rust library capable of managing multiple games.

### Phase 3: MCP

- Expose game lifecycle tools.
- Expose observation and gameplay tools.
- Expose deck management tools.
- Expose simulation tools.
- Test interactions using an MCP client.

Deliverable: An AI agent can create, inspect and play Commander games through MCP.

### Phase 4: Simulation

- Implement batch simulation.
- Collect statistics.
- Support reproducible seeds.
- Compare deck versions.
- Generate useful game summaries.

Deliverable: An AI agent can evaluate deck changes against automated opponents.

### Phase 5: Discord

- Implement Discord bot integration.
- Add game creation and joining.
- Add gameplay interactions.
- Publish game events.
- Add private player views.
- Add simulation result displays.

Deliverable: Humans and AI agents can participate in the same Commander games.

## Engineering Guidelines

- Prefer native Rust integration with Ironsmith.
- Keep the core library independent of Discord and MCP.
- Avoid unnecessary microservices.
- Avoid requiring a separate database server.
- Use asynchronous execution for long-running simulations.
- Keep game execution deterministic where possible.
- Record enough information to reproduce failures.
- Use typed errors rather than silently ignoring failures.
- Do not prematurely introduce complex infrastructure.
- Keep interfaces stable and well documented.
- Write integration tests around actual gameplay scenarios.

## First Task

Do not immediately start implementing all phases.

First inspect the current Ironsmith repository and determine:

1. How to construct a complete multiplayer game.
2. How to register and load Commander deck cards.
3. How to initialize player decks and opening hands.
4. How to advance the game through priority and turn phases.
5. How to route player decisions through `DecisionMaker`.
6. How to determine game completion and winners.
7. What state is owned by Ironsmith versus what must be managed by this application.
8. Whether full game state can be cloned, serialized, restored and replayed.

Then propose a minimal integration design and implement a small proof of concept that runs a complete automated game.

Do not build the MCP or Discord layers until this integration has been demonstrated.

The end goal is an AI-powered Commander playtesting environment where deck construction, gameplay, simulation and analysis all work together.
