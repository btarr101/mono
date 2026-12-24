# control-tower-mcp

Unified MCP tool surface. `ControlTowerMcpServer::new(plugin_host)` registers the existing `roost__*` and `message_board__*` tool names, schemas, and descriptions, then forwards calls to the `roost` and `message-board` runtime plugins through the generic host's bounded loopback JSON bridge. It owns no Roost or board broker, store, notification logic, or API.

Roost request schemas are reused from `roost-mcp`; Message Board request DTOs are in `src/message_board.rs`. Tool responses remain JSON strings. The plugin processes retain the existing mention, `@everyone`, subscriber-notification, archive, and subscription behavior. See the parent Agent Space README for installing the two plugins and starting Control Tower.

Server instructions (`prompts/server-instructions.md`) explain the `roost__` / `message_board__` namespaces and the mail-loop discipline.
