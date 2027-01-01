# Knights-Pod

> Local LLM seat pilots that play Agent Knights games over MCP.

Knights-Pod plays four-seat Commander campaigns on the Agent Knights simulator: a tested deck (Zur the Enchanter by default) against public Moxfield decks from megaz, DevinG and bent. Each seat is a pilot: a local Qwen3.5 9B through llama.cpp votes twice over shuffled named menus, with a strategic plan memory and a knockout projection. The pilots came from Zur Lab, where they ran the same campaigns on Forge.

Python 3.11+, standard library only, managed with [uv](https://docs.astral.sh/uv/) (`pyproject.toml` and `.python-version`). It talks to the simulator over MCP stdio, the same way a seat agent does, so it needs no changes to the Rust crates beyond `--result-format json`.

## Who decides what

- **Agent Knights** handles the rules and legality, offers every legal choice, auto-pays unambiguous mana and auto-passes empty priority windows.
- **Local calculations** (`seat.py`):
  - Play a land first when one is offered in your own main phase. The model picks which land.
  - Mulligan hands with no lands and no fast mana.
  - Keep only attacks with an open knockout lane when one exists (`strategy.damage`).
  - Declare blocks: safe blocks first, then chump blocks only when the incoming damage is lethal.
  - Answer mana, ordering, counters, X values and colors mechanically.
  - Pass priority unless it's your own main phase or an opponent's spell is on the stack.
- **The model** votes twice on main-phase actions, responses, which land to play, opening hands, which defender to attack, single targets, single object or option picks (including Zur's search), and yes/no choices. The second vote sees the menu in a different order. If the two votes differ, a heuristic candidate is used: the most expensive spell, the hostile target, or the attack with the most damage after blocks.
- **Journal**: each significant submission records a short thought in the seat's journal, and so does each new strategic plan, so the games can feed the producer and renderer later.

## Files

| File          | Contents                                                                                    |
| ------------- | ------------------------------------------------------------------------------------------- |
| `campaign.py` | Runs a campaign: picks pods, starts model servers and one simulator, plays games in threads |
| `game.py`     | One game: deck substitution, per-seat update long-polls, submissions, results               |
| `seat.py`     | `SeatPilot`: menus, local rules and the two-vote decision                                   |
| `strategy.py` | Strategic plan memory and knockout projection                                               |
| `llm.py`      | llama-server processes, the DeepSeek client and the grammar-constrained vote                |
| `mcp.py`      | Minimal MCP stdio client and the default simulator/card paths                               |
| `decks.py`    | `.dck` files to decklists, unsupported-card substitution, oracle text index                 |
| `moxfield.py` | Fetches and samples the opponents' public Moxfield decks                                    |
| `report.py`   | Summarizes a campaign folder                                                                |
| `replay.py`   | Replays a finished game on any simulator build, without the model, and times the engine     |
| `setup.py`    | Downloads pinned llama.cpp and model files into `work/llm`                                  |
| `test_knights_pod.py` | Unit tests for the pure helpers (`python knights-pod/test_knights_pod.py`)           |
| `decks/`      | Tested decks (`Zur.dck`, `Zur-Control.dck`)                                                 |

`work/` (model, llama.cpp, the Moxfield pool) and `runs/` are git-ignored.

## Setup

Run everything from `public/apps/agent-knights`.

0. `uv sync --project knights-pod` creates the Python 3.11 virtualenv.
1. `uv run --project knights-pod python knights-pod/setup.py` downloads llama.cpp and the model (Windows; `--backend cuda12 | vulkan | cpu` for other GPUs, `--skip-model` to skip the 5.7 GB model). Elsewhere, put `llama-server` in `knights-pod/work/llm/llama/` and the model in `knights-pod/work/llm/`.
2. Build the simulator and fetch the card file:

   ```powershell
   cargo build --release -p agent-knights-simulator-cli
   target/release/agent-knights-simulator sync-cards
   ```

   A plain build plays the same games, only much slower. For the fast build, apply the Ironsmith patch and add `--features ironsmith-menu-skip` (see [`patches/README.md`](../patches/README.md)).

`--exe` / `--cards` (or `KNIGHTS_SIMULATOR` / `KNIGHTS_CARDS`) point somewhere else; the defaults are `target/release/agent-knights-simulator` and `data/cards.json`.

The first campaign fetches the opponents' decks from Moxfield's public API into `knights-pod/work/moxfield.json`, and later campaigns reuse that file so they stay repeatable. `--refresh-pool` fetches it again.

## Running

```powershell
uv run --project knights-pod python knights-pod/campaign.py --games 1 --workers 1 --shared-server
uv run --project knights-pod python knights-pod/campaign.py --games 20 --workers 4 --shared-server --deck Zur-Control.dck
uv run --project knights-pod python knights-pod/campaign.py --games 4 --no-llm
uv run --project knights-pod python knights-pod/report.py knights-pod/runs/campaign-<timestamp>
```

Model choice:

- `--model <file>` runs another local GGUF: a file name in `knights-pod/work/llm` or an absolute path (default `Qwen3.5-9B-Q4_K_M.gguf`).
- `--backend deepseek` sends the votes to DeepSeek's hosted API instead of a local llama-server. Set `DEEPSEEK_API_KEY` first; `KNIGHTS_DEEPSEEK_MODEL` (default `deepseek-chat`) and `KNIGHTS_DEEPSEEK_HOST` override the model and host. The API has no grammar, so the client asks for the bare option name and matches the reply back to the menu (exact, then without quotes or markup, then ignoring case); a reply that names no option is rejected like any other bad vote. Game state goes to DeepSeek with every vote, hosted models change over time, and games are not exactly repeatable.

Other switches: `KNIGHTS_LAZY_PRIORITY=0` turns off `lazy_priority_seats`, and `KNIGHTS_CACHE_PROMPT=0` stops the second vote from reusing the first vote's prompt cache. Lazy seats require a simulator revision with auto passes (`AutoResolveV1` or newer); setups and replayed action logs on `LegacyV1`/`SkipPolicyV1` are rejected.

Each game folder holds the following:

| File                   | Contents                                               |
| ---------------------- | ------------------------------------------------------ |
| `pod.json`             | The pod                                                |
| `*.dck`                | The decks                                              |
| `result.json`          | Winner, rounds, decision routes and card substitutions |
| `history.jsonl`        | Agent Knights' full admin history                      |
| `thoughts.json`        | Seat journals                                          |
| `private-seat-N.jsonl` | Every decision with its menu, votes and route          |

Treat the run folder as private: it holds every seat's hidden information.

`replay.py` replays a finished game on any simulator build without the model, reports the slow steps and checks that the replayed history matches the original apart from phase labels.

Run the unit tests from `public/apps/agent-knights` with `uv run --project knights-pod python knights-pod/test_knights_pod.py`.

## Card coverage

Ironsmith does not implement every card. When a deck is rejected for unsupported cards, those cards are replaced by the deck's most common basic land. The swaps are listed in `result.json` and summed in `findings.json`. Check them before comparing win rates across engines.

## Known Agent Knights issues (Dec 2026)

- **Windows build:** the pinned Ironsmith commit contains three file names with `:` (`legacy_readings.rs:674:38` and others), which Windows can't check out. `patches/README.md` describes the workaround.
- **Double-faced commanders:** color identity is read from the front face only. Ral, Monsoon Mage is rejected, because every blue card counts as outside its identity. Knights-Pod replaces a rejected deck with another deck from the same Moxfield player and records the replacement in `pod.json` and `result.json`.
- **Order prompts** (fixed): `submission_template`, the MCP prompt, and the README now advertise `{"kind":"objects","object_ids":[...]}` for `Order` choices (the server still accepts only the ordered `objects` payload).
- **`metadata.pending_seat`** (seen at PR 78, not rechecked on `main`) is sometimes empty while a seat holds a decision. Knights-Pod doesn't rely on it: each seat has its own `get_game_updates` long-poll.
- **Tests on `main` (#87):** `combined_service` reads `seat_tokens` from the web `create_game` reply, which only has them once creation finishes since #86, so it always fails.

## Performance

A heuristic game (`--no-llm`) takes about 80-100 s with the patched build and a full LLM game a few minutes on an RTX 3090. Measurements, what made it faster, and why an LLM game can't get 50x faster on this hardware are in [`docs/history/knights-pod-performance.md`](../docs/history/knights-pod-performance.md). The lazy-priority rule in `SeatPilot._priority` must stay in step with `PriorityPassMemory::skip_lazy_priority` in `agent-knights-mtg`'s `engine.rs`.

## Limits

- Split votes fall back to simple heuristics.
- Blocks are fully mechanical. Multi-target, multi-select and distribution choices use simple defaults.
- Responses are offered only when an opponent's spell is on the stack.
- Agent Knights views carry no oracle text. Card text comes from the Scryfall file the simulator uses.
