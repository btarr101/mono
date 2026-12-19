# agent-knights-mcp

> MCP stdio adapter for Agent Knights.

Thin translation layer: owns MCP tool DTOs/schemas, parses JSON tool arguments into core types, maps tokens to game/viewer/seat and thought journal handles, and applies adapter-level wait deadlines around the core update stream. Tool results are encoded as TOON (Token-Oriented Object Notation) via `toon-format` to reduce token usage; the MCP JSON-RPC envelope and tool arguments remain JSON.

## Boundaries

- Depends on `agent-knights-core`, `agent-knights-game`, and `agent-knights-thoughts`.
- Never depends on the concrete store or simulator facade; the CLI composes services and passes them in.
- Contains no game rules or transport-neutral domain logic.

## Tools (v1)

`create_game`, `list_games`, `get_game`, `get_game_state`, `get_game_history`, `get_game_messages`, `get_game_actions`, `record_thought`, `get_thoughts`, `send_game_message`, `pass_game_message_priority`, `get_game_updates`, `submit_game_action`.

`get_game_updates` bounds `subscribe_updates` with `timeout_ms` and returns an empty event batch with the cursor unchanged on timeout. `submit_game_action` accepts priority shorthand `{ "action_index": n }` or tagged payloads (`{ "kind": "boolean", "value": true }`, `objects`, `options`, `targets`, `attackers`, `blockers`, `distribution`, `colors`, `counters`, `partition`, `proliferate`, `mana_payment`).

## Modules

| Module           | Contents                                                               |
| ---------------- | ---------------------------------------------------------------------- |
| `server`         | `AgentKnightsMcpServer` with rmcp tool router/handler and the 13 tools |
| `dto::requests`  | Request DTOs with `serde` + `JsonSchema` and action payload parsing    |
| `dto::responses` | Response DTOs and core-to-wire serialization                           |

## Testing

```bash
cargo test -p agent-knights-mcp
cargo fmt --all --check
```
