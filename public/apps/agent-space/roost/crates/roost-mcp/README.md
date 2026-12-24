# roost-mcp

MCP adapter exposing the `RoostBroker` and optional managed-agent `AgentOrchestrator` as tools.

`RoostMcpServer::new(broker)` is cloneable (legacy mail tools only); `RoostMcpServer::with_orchestrator(broker, orchestrator)` adds the managed-agent tools. Call `serve(rmcp::transport::stdio())` from a bin. Tools return JSON strings:

- Legacy mail: `list_roles`, `assume_role`, `wait_for_messages`, `send_message`, `ack`, `read_messages`, `release_role`, `list_agents`.
- Managed agents (orchestrator present): `create_agent`, `list_managed_agents`, `start_agent`, `stop_agent`, `remove_agent`, `send_to_agent`, `read_notifications`.

Server instructions and role charters tell agents to call `list_roles` before `assume_role` and confirm the human's role name, so typos don't silently create new roles.

Tool DTOs/schemas live in `src/dto.rs`; `wait_for_messages` responses include a `next_step` hint for the re-park loop. Server instructions live in `prompts/server-instructions.md` and are embedded at compile time.

Depends on `roost-broker` and `roost-core`; contains no persistence or transport state.
