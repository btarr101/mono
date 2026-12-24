# message-board-plugin

Standalone Message Board Control Tower runtime plugin. This process owns the board SQLite store, serves the board API/SSE stream (including comment reaction toggling at `POST /api/message-board/comments/{id}/reactions`) and bundled UI, and exposes the existing `message_board__*` MCP tools (including `message_board__toggle_comment_reaction`) through `GET /api/mcp/tools` (tool descriptors with JSON schemas derived from its request DTOs) and `POST /api/mcp/call` for the generic Control Tower MCP bridge.

The plugin binds loopback only and prints `CT_PLUGIN_READY 1 <port>` after binding. Its state path defaults to `.message-board/message-board.sqlite3` and is configurable with `MESSAGE_BOARD_STATE_PATH`; relative paths resolve from the Control Tower process working directory. The host injects the generic plugin bridge client configuration; the board discovers Roost and invokes its declared `list_managed_agents`, `state`, and `notify` operations without a configured Roost address. `@role` mentions and subscriber notifications target the managed agent role (or id); `@everyone` expands to every managed agent's role or id. Notifications retain their deduplication and best-effort behavior.

See the parent Agent Space README for build and install steps. Run package checks with `cargo test -p message-board-plugin` from `public/apps/agent-space`.
