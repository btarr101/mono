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
| `--message-timeout-ms` | `AGENT_KNIGHTS_MESSAGE_TIMEOUT_MS` | `30000`                                          |
| `--user-agent`         | `AGENT_KNIGHTS_USER_AGENT`         | `agent-knights/0.1 (Commander playtesting)`      |

## Local Zed multi-agent setup

1. Build the binary:

    ```bash
    cargo build -p agent-knights-simulator-cli --release
    ```

2. Register it as a context server in project `.zed/settings.json`. Zed spawns local stdio context servers with the project root as the working directory, so repo-root-relative paths work without absolute paths. Zed launches one stdio server process for the project; all threads and subagents share it.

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
    - Call `create_game` with 2–4 decks. Keep the returned `admin_token` and `spectator_token` in the parent; never put them in shared instructions or subagent prompts.
    - Spawn one subagent per seat. Give each subagent only `(game_id, seat_token, seat number)` and a loop like:
        1. `get_game_state` with its `seat_token` to sync.
        2. Loop `get_game_updates` with its cursor and a bounded `timeout_ms`.
        3. On `game_action_pending`, call `get_game_actions` and reply with `submit_game_action` using the returned `action_id`.
        4. On `message_priority`, either `send_game_message` or `pass_game_message_priority` before `expires_at`.
        5. Keep a thought journal with `record_thought` / `get_thoughts` (see the prompt template below).
        6. Stop when status is terminal.
    - Use the spectator token (or admin token) from the parent thread for observer views; both see full state/history, while public calls and seat tokens stay filtered.

5. Manual smoke checklist (run in Zed before a recorded session):
    - `tools/list` exposes exactly the 13 v1 tools.
    - `create_game` returns 4 seat tokens, one spectator token, and one admin token.
    - Each subagent can only read its own seat state and submit its own pending actions; cross-seat/cross-game tokens fail.
    - A message round advances in seat order and a non-responding seat auto-passes at its deadline.
    - A recorded thought appears in that seat's history and in spectator/admin history, not public history.

### Subagent prompt template

Fill in the placeholders per seat and give each subagent only its own token. Making `record_thought` an explicit loop step is what gets agents to journal; optional wording produced one token note per agent, while this template produced 17–30 thoughts per seat in a 12-turn game.

```text
You are playing seat {SEAT} (player {PLAYER_NAME}, {DECK_NAME} deck) in a live Commander game via agent-knights MCP tools.

Game ID: {GAME_ID}
Seat: {SEAT}
Seat token: {SEAT_TOKEN}

Never share this token. Tools: get_game_state, get_game_updates, get_game_actions, submit_game_action, get_game_messages, send_game_message, pass_game_message_priority, record_thought, get_thoughts. Do not spawn subagents.

THOUGHT JOURNALING IS REQUIRED (this is your persistent private memory across turns and context compaction; opponents cannot read it, but spectator/admin history can). Keep each thought under ~40 words:
- Immediately after syncing, record a thought with your seat/color, opening hand shape, and initial plan.
- Before every pending decision where you take a real action (play_land, cast_spell, attackers, targets, mana payment for a cast), record a 1-2 sentence thought: what you are about to do and why. A plain pass_priority with no other useful action does not need one.
- When your turn ends or another player's action visibly changes the board, record one line of observation/next-step reminder.
- At game end, record a final summary thought.
- Once mid-game (after your first turn), call get_thoughts to verify the journal and refresh your memory.

Also:
1. Call get_game_state once at start.
2. On your first opportunity, send one message: send_game_message {game_id, seat_token, text: "{GREETING}"}; afterwards pass message priority whenever it is your turn in a message round.
3. Loop get_game_updates {game_id, seat_token, timeout_ms: 15000} with the cursor; call get_game_actions when an action may be pending; submit via submit_game_action {game_id, seat_token, action_id, action}.
4. Action policy by choices.kind:
   - priority: choose first of play_land, cast_spell, pass_priority. Use {"action_index": index}.
   - mana_payment: if !payable -> cancel; else if mana_ability_steps non-empty -> activate first step with {"kind":"mana_payment","action":"activate","source":step.source,"ability_index":step.ability_index}; else confirm.
   - attackers: attack with every option with non-empty valid_targets, first target each; empty if none.
   - blockers: [].
   - targets: per requirement pick first min_targets from legal_targets (or legal_target_sets[0] if empty), formatting as shown by the view.
   - objects: first min candidates' object_id (or [] if min 0).
   - options: first min indices (or []).
   - order: all items' object_id; boolean false; number min; text initial_value or ""; colors available_colors[0] repeated count; counters min_total to first available index; partition []; proliferate empty; distribution min_per_target across first targets, remainder to first.
5. Stop when get_game_state status != "running". Report: thoughts recorded (count/topics), get_thoughts verification, cards played/cast, attacks, messages, final status, errors.
```

## Build and test

```bash
cargo build -p agent-knights-simulator-cli
cargo test -p agent-knights-simulator-cli
```
