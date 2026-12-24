# control-tower-mcp

Generic MCP tool surface for Control Tower. It owns no plugin tool names, schemas, DTOs, brokers, stores, or domain logic.

At `tools/list`, `ControlTowerMcpServer` asks `ControlTowerPluginHost::list_tools` for the catalogs available plugins advertise at `GET /api/mcp/tools`, validates namespacing, and exposes the aggregated tools. At `tools/call`, it resolves the plugin that owns the tool name's namespace (`message_board__*` -> `message-board`, `roost__*` -> `roost`) and forwards `{name, arguments}` to that plugin's `POST /api/mcp/call` without a host-imposed timeout. Plugin results and errors are returned as MCP tool content.

Tool discovery is dynamic: adding or restarting a plugin changes the exposed tool list without editing this crate. Unavailable plugins contribute no tools. See `control-tower-plugin` for manifest, namespace, validation, and bridge limits.

Server instructions (`prompts/server-instructions.md`) explain the `roost__` / `message_board__` namespaces and the managed push-agent loop.
