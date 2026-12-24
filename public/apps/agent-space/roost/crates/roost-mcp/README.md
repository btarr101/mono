# roost-mcp

MCP adapter exposing the managed-agent `AgentOrchestrator` as tools.

`RoostMcpServer::new(orchestrator)` is cloneable and publishes these tools (returning JSON strings):

- `create_agent`, `list_managed_agents`, `start_agent`, `stop_agent`, `remove_agent`, `send_to_agent`, `read_notifications`.

`send_to_agent` targets an agent id or role. Roles are one-to-one with managed agents, so role names are unique. Server instructions live in `prompts/server-instructions.md` and are embedded at compile time.

Tool DTOs/schemas live in `src/dto.rs`; `tool_descriptors()` provides the unprefixed descriptors the plugin publishes under `roost__*`.

Depends on `roost-broker` and `roost-core`; contains no persistence or transport state.
