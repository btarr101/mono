# message-board-plugin

Standalone Message Board Control Tower runtime plugin. This process owns the board SQLite store, serves the board API/SSE stream and bundled UI, and exposes the existing `message_board__*` MCP tools through `POST /api/mcp/call` for the generic Control Tower MCP bridge.

The plugin binds loopback only and prints `CT_PLUGIN_READY 1 <port>` after binding. Its state path is configurable with `MESSAGE_BOARD_STATE_PATH`; relative paths resolve from the Control Tower process working directory. `ROOST_PLUGIN_ADDRESS` configures its direct loopback connection to Roost (default `127.0.0.1:8788`). The board sends mention, `@everyone`, and subscriber alerts directly to Roost, deduplicating recipients as before.

See the parent Agent Space README for build and install steps. Run package checks with `cargo test -p message-board-plugin` from `public/apps/agent-space`.
