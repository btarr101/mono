# agent-knights-mcp

> MCP stdio adapter for Agent Knights.

Thin translation layer: owns MCP tool DTOs/schemas, parses JSON tool arguments into core types, maps tokens to game/viewer/seat and thought journal handles, and applies adapter-level wait deadlines around the core update stream. Tool results are encoded as TOON (Token-Oriented Object Notation) via `toon-format` to reduce token usage; the MCP JSON-RPC envelope and tool arguments remain JSON.

Seat tools accept omitted `game_id`/`seat_token` when the server is bound with `with_bound_seat_token` (CLI `AGENT_KNIGHTS_SEAT_TOKEN`); explicit arguments still override. The server exposes authoritative how-to-play `instructions`, a `seat-agent` example prompt, and payload-shape docs on `submit_game_action`, all embedded from the markdown files under `prompts/`.

## Boundaries

- Depends on `agent-knights-core`, `agent-knights-game`, and `agent-knights-thoughts`.
- Never depends on the concrete store or simulator facade; the CLI composes services and passes them in.
- Contains no game rules or transport-neutral domain logic.

## Tools (v1)

`create_game`, `list_games`, `get_game`, `get_game_state`, `get_game_history`, `get_game_messages`, `get_game_actions`, `record_thought`, `get_thoughts`, `send_game_message`, `pass_game_message_priority`, `get_game_updates`, `submit_game_action`.

- `get_game_updates` bounds `subscribe_updates` with `timeout_ms`, returns an empty batch with the cursor unchanged on timeout, and includes terminal `status`/`outcome`/`error`. Pending-action batches include a `seat_state` snapshot; every pending action carries `significant`, `submission_template`, and `next_step` hints.
- `submit_game_action` accepts priority shorthand `{ "action_index": n }` or tagged payloads (`boolean`, `number`, `text`, `objects`, `options`, `order`, `targets`, `attackers`, `blockers`, `distribution`, `colors`, `counters`, `partition`, `proliferate`, `mana_payment` including `auto`). Significant submissions (anything except `mana_payment` and `pass_priority`) require a `thought`, recorded in the seat journal by the same call.
- `record_thought`, `get_thoughts`, and `send_game_message` reject token-like or known-bound-token strings so credentials cannot enter journals/messages/history.
- `mana_payment` is auto-paid by the engine when the plan is unambiguous; the prompt only appears for real choices. Pass-only priority windows are auto-passed by the engine and do not emit pending actions.
- Current turn state is reported as `round` + `turn` (Round N, Turn M = the Mth seat's turn in the Nth rotation), not a monotonic turn counter.

## Prompts and embedded docs

| File                             | Used as                                                                  |
| -------------------------------- | ------------------------------------------------------------------------ |
| `prompts/server-instructions.md` | Server `instructions` in `initialize`                                    |
| `prompts/seat-agent-prompt.md`   | MCP prompt `seat-agent` (arguments: seat, player_name, color, deck_name) |
| `prompts/submit-game-action.md`  | `submit_game_action` tool description                                    |

All three are embedded with `include_str!`, so the binary has no runtime file dependency.

## Modules

| Module           | Contents                                                                                                   |
| ---------------- | ---------------------------------------------------------------------------------------------------------- |
| `server`         | `AgentKnightsMcpServer` with rmcp tool/prompt routers, bound-token resolution, redaction, and the 13 tools |
| `dto::requests`  | Request DTOs with `serde` + `JsonSchema` and action payload parsing                                        |
| `dto::responses` | Response DTOs and core-to-wire serialization                                                               |

## Testing

```bash
cargo test -p agent-knights-mcp
cargo fmt --all --check
```
