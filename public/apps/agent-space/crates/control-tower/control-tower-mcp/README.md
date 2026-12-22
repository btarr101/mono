# control-tower-mcp

Unified MCP server exposing component tools with namespaced names.

`ControlTowerMcpServer::new(roost: RoostBroker)` serves the roost tools as `roost__list_roles`, `roost__assume_role`, `roost__wait_for_messages`, `roost__send_message`, `roost__ack`, `roost__read_messages`, `roost__release_role`, `roost__list_agents`. It reuses the request/response DTOs from `roost-mcp` and returns JSON strings. Instructions tell agents to call `roost__list_roles` before `roost__assume_role` to confirm the human's role name.

Server instructions (`prompts/server-instructions.md`) explain the `roost__` namespace and the mail-loop discipline.
