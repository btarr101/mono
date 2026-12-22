# roost-mcp

MCP adapter exposing the `RoostBroker` as stdio tools.

`RoostMcpServer::new(broker)` is cloneable; call `serve(rmcp::transport::stdio())` from a bin. Tools return JSON strings:

- `list_roles`, `assume_role`, `wait_for_messages`, `send_message`, `ack`, `read_messages`, `release_role`, `list_agents`.

Server instructions and role charters tell agents to call `list_roles` before `assume_role` and confirm the human's role name, so typos don't silently create new roles.

Tool DTOs/schemas live in `src/dto.rs`; `wait_for_messages` responses include a `next_step` hint for the re-park loop. Server instructions live in `prompts/server-instructions.md` and are embedded at compile time.

Depends on `roost-broker` and `roost-core`; contains no persistence or transport state.
