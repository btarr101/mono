# mtg-mcp

Commander deck validation, seeded simulation batches, and live interactive Commander games
backed by Ironsmith.

## Setup

The MCP server needs a Scryfall-shaped `cards.json` file. Run the Rust `sync-cards`
mode to download Scryfall's Oracle Cards bulk data and write the JSON array this app
expects:

```sh
cargo run --manifest-path public/apps/mtg-mcp/Cargo.toml -- sync-cards
```

Configuration is loaded from the environment (and `.env` in debug builds) through
`serde-envfile`:

| Variable              | Default                               | Meaning                                                                                            |
| --------------------- | ------------------------------------- | -------------------------------------------------------------------------------------------------- |
| `MTG_MCP_DATA_DIR`    | `public/apps/mtg-mcp/data`            | Directory for the card catalog and default SQLite database                                         |
| `MTG_MCP_CARDS_JSON`  | `<data dir>/cards.json`               | Scryfall-shaped oracle card catalog                                                                |
| `DATABASE_URL`        | `sqlite://<data dir>/mtg-mcp.sqlite3` | sqlx connection URL; SQLite is implemented now, Postgres can plug into the `SimulationStore` trait |
| `MOXFIELD_USER_AGENT` | `mtg-mcp/0.1 (Commander playtesting)` | User-Agent for Moxfield/Archidekt requests                                                         |
| `SCRYFALL_USER_AGENT` | `mtg-mcp/0.1 (Commander playtesting)` | User-Agent for Scryfall requests                                                                   |

The `data/` directory is ignored by git.

Run the server directly with:

```sh
cargo run --release --quiet --manifest-path public/apps/mtg-mcp/Cargo.toml
```

The project-local `.zed/settings.json` registers this command as the `mtg-mcp` context
server. The tools are available in normal Agent Panel chat; mention `mtg-mcp` in the
prompt to help the model choose them.

In Zed:

1. Run `agent: open settings` → **Settings → AI → MCP Servers** and confirm `mtg-mcp` has a
   green active indicator. If it was just added, reload the window or restart the server
   from that page.
2. Prompt the agent to use `mtg-mcp` tools (for example, "Use mtg-mcp to validate this deck").

## MCP tools

Deck and simulation:

- `validate_deck` — parse and validate a raw Commander decklist, deck file, or deck URL.
- `run_simulation` — queue 2–4 player games from deck inputs (raw text, file paths, or Moxfield/Archidekt URLs).
- `get_simulation` — read progress, aggregate results, and game IDs.

Interactive games:

- `create_game` — create a live 2–4 player Commander game. Pass `controllers` per seat (`"human"` or `"policy"`); defaults to seat 0 human and the rest policy.
- `list_games` / `get_game` — list games or read one game's status, turn, phase, and pending decision summary.
- `get_game_view` — read a seat-specific board view. Only that seat's hand and private information are shown.
- `get_legal_actions` — return the full pending decision for a seat: legal priority actions, options, targets, candidates, and constraints.
- `take_action` — choose a priority action by index from `get_legal_actions`.
- `pass_priority` — shortcut for the `pass_priority` priority action.
- `submit_decision` — answer any non-priority decision with a decision-shaped JSON response.
- `resume_game` — reload a persisted interactive game from its last committed decision.
- `end_game` — abandon a live game.

Shared logs:

- `get_game_log` — page through a simulated or interactive game's typed event log.
- `get_diagnostics_log` — read recent server diagnostics lines: card catalog compilation progress and live simulation turn/policy tracing. Optional `lines` tail size and `contains` substring filter.

Diagnostics are appended to `<data dir>/mtg-mcp.log` while the server runs, so a
simulation that is still running (or stuck mid-turn) can be inspected before it
finishes.

Decklists are MTGO/Arena text with a `Commander` section:

```text
Commander
1 Isamaru, Hound of Konda

Deck
1 Sol Ring
...
98 Plains
```

## Driving an interactive game

1. `create_game` with decks and optional `controllers`.
2. `get_game_view` for the human seat when you need board state.
3. `get_legal_actions` with the seat number to see the pending decision.
4. Submit it with `take_action`, `pass_priority`, or `submit_decision` using the returned `request_id`.
5. Repeat until the game is `completed` or `aborted`.

A stale or mismatched `request_id` is rejected. The engine validates every priority
action and the session validates decision responses before resuming the game thread.

Interactive games are persisted to the SQLite store as their setup plus a committed
decision log. Running or stalled games are replayed and resumed automatically when
the server starts. If a decision takes longer than 30 seconds to advance the engine,
the game is marked `stalled` without committing that reply; `resume_game` restarts it
from the previous committed decision so a stuck engine action doesn't lose the game.

`submit_decision` response shapes, selected by the pending decision `kind`:

| Decision kind                          | Response JSON                                                                                                    |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `boolean`                              | `{"value": true}`                                                                                                |
| `number`                               | `{"value": 3}`                                                                                                   |
| `text_input`                           | `{"value": "Sol Ring"}`                                                                                          |
| `select_objects`, `order`, `partition` | `{"objects": [123, 456]}`                                                                                        |
| `select_options`                       | `{"options": [0, 2]}`                                                                                            |
| `targets`                              | `{"targets": [{"kind": "player", "seat": 1}, {"kind": "object", "id": 123}]}`                                    |
| `attackers`                            | `{"attackers": [{"creature": 123, "target": {"kind": "player", "seat": 1}}]}`                                    |
| `blockers`                             | `{"blockers": [{"blocker": 123, "attacker": 456}]}`                                                              |
| `distribute`                           | `{"distribution": [{"target": {"kind": "object", "id": 123}, "amount": 2}]}`                                     |
| `colors`                               | `{"colors": ["white", "white"]}`                                                                                 |
| `counters`                             | `{"allocations": [{"index": 0, "count": 1}]}`                                                                    |
| `proliferate`                          | `{"permanents": [123], "players": [0]}`                                                                          |
| `mana_payment`                         | `{"action": "confirm"}` or `{"action": "cancel"}` or `{"action": "activate", "source": 123, "ability_index": 0}` |

Priority decisions use `take_action` or `pass_priority` instead of `submit_decision`.

## Current limits

Opening hands are drawn and kept automatically. Explicit mulligan policies and richer
metrics are still follow-up work.
