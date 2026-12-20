# agent-knights-simulator (CLI)

> Standalone simulator CLI and MCP stdio host for Agent Knights.

Package name is `agent-knights-simulator-cli`; the executable target is `agent-knights-simulator`. Wires the simulator facade and MCP adapter only.

## Modes

- `server` (default): serves MCP over stdio. Stdout stays reserved for protocol messages; diagnostics go to stderr. On stdin close the server shuts down live games and exits.
- `sync-cards`: downloads Scryfall oracle cards to the configured cards path.

MCP tool results are TOON-encoded (Token-Oriented Object Notation) by the adapter; the JSON-RPC envelope and tool arguments stay JSON.

## Configuration

Flags override environment variables (`.env` is also loaded when present):

| Flag                   | Env                                | Default                                          |
| ---------------------- | ---------------------------------- | ------------------------------------------------ |
| `--signing-secret`     | `AGENT_KNIGHTS_SIGNING_SECRET`     | ephemeral per-process secret (warning on stderr) |
| `--token-issuer`       | `AGENT_KNIGHTS_TOKEN_ISSUER`       | `agent-knights`                                  |
| `--token-ttl-seconds`  | `AGENT_KNIGHTS_TOKEN_TTL_SECONDS`  | `86400`                                          |
| `--store-path`         | `AGENT_KNIGHTS_STORE_PATH`         | unset → in-memory store                          |
| `--cards-path`         | `AGENT_KNIGHTS_CARDS_PATH`         | `data/cards.json`                                |
| `--default-max-turns`  | `AGENT_KNIGHTS_DEFAULT_MAX_TURNS`  | `200`                                            |
| `--message-timeout-ms` | `AGENT_KNIGHTS_MESSAGE_TIMEOUT_MS` | `10000`                                          |
| `--user-agent`         | `AGENT_KNIGHTS_USER_AGENT`         | `agent-knights/0.1 (Commander playtesting)`      |
| `--seat-token`         | `AGENT_KNIGHTS_SEAT_TOKEN`         | unset (explicit `seat_token` args required)      |
| `--token`              | `AGENT_KNIGHTS_TOKEN`              | unset (public viewer default)                    |

When `AGENT_KNIGHTS_SEAT_TOKEN` is set, the server verifies it at startup and binds the process to that seat/game: seat tools accept omitted `game_id`/`seat_token`, and viewer tools default to the seat view. `AGENT_KNIGHTS_TOKEN` binds a spectator/admin/seat token as the default viewer credential; if it is a seat JWT it also binds seat tools (`bound_seat_token`). Explicit arguments still override bound tokens.

## Local Zed multi-agent setup

1. Build the binary:

    ```bash
    cargo build -p agent-knights-simulator-cli --release
    ```

2. Register it as a context server in project `.zed/settings.json`. Zed spawns local stdio context servers with the project root as the working directory, so repo-root-relative paths work without absolute paths. Zed launches one shared stdio server process for the project; all threads and subagents share it, and it is **unbound** unless a token is configured in the process environment.

    ```json
    {
        "context_servers": {
            "agent-knights": {
                "command": "cargo",
                "args": [
                    "run",
                    "--release",
                    "--quiet",
                    "--manifest-path",
                    "public/apps/agent-knights/Cargo.toml",
                    "-p",
                    "agent-knights-simulator-cli",
                    "--",
                    "server"
                ],
                "remote": true,
                "env": {
                    "AGENT_KNIGHTS_CARDS_PATH": "public/apps/agent-knights/data/cards.json",
                    "AGENT_KNIGHTS_STORE_PATH": "public/apps/agent-knights/data/manual-smoke.sqlite3"
                }
            }
        }
    }
    ```

    The `public/apps/agent-knights/data/` directory is gitignored; put your `cards.json` there (or symlink an existing catalog) and optionally set `AGENT_KNIGHTS_SIGNING_SECRET` in your user settings.

3. Allow-list the 13 `agent-knights` MCP tools in Zed's tool permissions so autonomous subagents can call `get_game_updates` / `submit_game_action` without per-call approval.

4. In a parent agent thread:
    - Call `create_game` with 2–4 decks. Keep the returned `admin_token` and `spectator_token` in the parent; never put them in shared instructions or subagent prompts. `create_game` also accepts optional `greetings` (one opening message per seat), `silent_seats` (seat indices that auto-pass message priority and are never woken for it), and `table_talk` (`off | turn_start | round_boundary | significant_event`; defaults to `round_boundary`).
    - Spawn one subagent per seat. Each seat should get the `seat-agent` MCP prompt (listed in `prompts/list`). On Zed's shared/unbound stdio connection, pass `(game_id, seat_token)` explicitly on every seat-tool call; if your host can bind per-agent env, give each agent its own server process with `AGENT_KNIGHTS_SEAT_TOKEN=<seat_token>` so seat tools can omit them.
    - The parent keeps the admin/spectator token for observer views; both see full state/history, while public calls and seat tokens stay filtered.
    - Keep `message_timeout_ms` short when table talk is enabled (default 10s per responder) so a quiet table does not stall conversation windows.

5. Manual smoke checklist (run in Zed before a recorded session):
    - `tools/list` exposes exactly the 13 v1 tools; `prompts/list` includes `seat-agent`.
    - `initialize` returns server instructions covering the update loop, round/turn, thoughts, mana auto-pay, and bound tokens.
    - `create_game` returns 4 seat tokens, one spectator token, and one admin token.
    - Each subagent can only read its own seat state and submit its own pending actions; cross-seat/cross-game tokens fail.
    - A message round advances in seat order (skipping silent seats) and a non-responding seat auto-passes at its deadline; server-opened table-talk windows appear as `message_priority` updates and `message_pending` in `get_game_actions`.
    - Public history advances during a turn (live engine events), not only after turn completion.
    - A recorded thought appears in that seat's history and in spectator/admin history, not public history.

### Subagent prompt

The prompt now lives in the MCP server as the `seat-agent` prompt, sourced from `crates/simulator/adapters/agent-knights-mcp/prompts/seat-agent-prompt.md` and embedded in the binary at compile time. The server's `instructions` (from `prompts/server-instructions.md`) and `submit_game_action` description (from `prompts/submit-game-action.md`) carry the protocol details; the per-seat prompt covers identity (including explicit tokens on an unbound shared connection), play-to-win judgment, table-talk triggers, and journal expectations (a once-per-turn plan plus short per-action justifications).

## Build and test

```bash
cargo build -p agent-knights-simulator-cli
cargo test -p agent-knights-simulator-cli
```
