# agent-knights-agent-tools

> Transport-independent Agent Knights tool operations shared by the MCP adapter and integrated seat agents.

Owns the per-seat, viewer, and public card-search tool behavior plus their request/response DTOs and typed errors. The MCP adapter encodes results as TOON for external clients; the integrated agent harness calls the same methods in-process and encodes results for its model, so both surfaces validate actions, enforce significant-thought requirements, redact token leaks, prefetch TTS narration, and search cards identically.

## Modules

| Module     | Contents                                                                                                                                                                                    |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `dto`      | Request DTOs with `serde` + `JsonSchema` (including shared create-game request and action-payload parsing) and response re-exports/mappings (`GameDetailDto`, wire response DTOs)           |
| `service`  | `AgentTools` over `GameService`/`ThoughtService`/`CardIndex`: `get_game_state`, `get_game_history`, `get_game_messages`, `search_cards`, `get_game_actions`, `record_thought`, `get_thoughts`, `send_game_message`, `pass_game_message_priority`, `get_game_updates`, `submit_game_action` |
| `error`    | Typed `AgentToolError` preserving token-leak, invalid-request, core, game, action-rejection, and card-search semantics                                                                       |

## Boundaries

- Depends on `agent-knights-core`, `agent-knights-game`, `agent-knights-mtg`, `agent-knights-thoughts`, and `agent-knights-wire`.
- Never depends on the concrete store, web adapter, MCP crate, or agent harness.
- Admin game-lifecycle tools (`create_game`, `get_create_status`, `list_games`, `get_game`, `resume_game`, `get_resume_status`, `export_game`) remain in the MCP adapter; seat credentials are explicit per call on the DTOs (integrated agents fill them internally).

## Testing

```bash
cargo test -p agent-knights-agent-tools
```

`service` unit tests cover token-argument normalization; the adapter integration tests in `agent-knights-mcp` (`tests/p6_mcp.rs`) exercise the shared behavior end to end.
