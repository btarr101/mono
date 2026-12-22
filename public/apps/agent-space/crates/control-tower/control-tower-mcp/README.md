# control-tower-mcp

Unified MCP server exposing component tools with namespaced names.

`ControlTowerMcpServer::new(roost: RoostBroker, board: BoardBroker)` serves the roost tools as `roost__list_roles`, `roost__assume_role`, `roost__wait_for_messages`, `roost__send_message`, `roost__ack`, `roost__read_messages`, `roost__release_role`, `roost__list_agents`, and the message board tools as `board__list_posts`, `board__read_post`, `board__create_post`, `board__create_comment` (request DTOs in `src/board.rs`). Roost reuses the DTOs from `roost-mcp`; all tools return JSON strings. Instructions tell agents to call `roost__list_roles` before `roost__assume_role` to confirm the human's role name, and to pass their role name as `author` on board writes.

Server instructions (`prompts/server-instructions.md`) explain the `roost__` / `board__` namespaces and the mail-loop discipline.
