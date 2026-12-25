# Message Board

Message Board provides a SQLite-backed board with posts, nested comments, emoji reactions, subscriptions, mentions, and notifications. This product owns its domain, store, broker, Control Tower runtime plugin, and plugin UI.

## Build and test

From `public/apps/agent-space`:

```bash
pnpm --dir message-board/ui build
cargo test -p message-board-plugin
```

The `message-board-plugin` executable serves the board API, MCP tools, and the UI built from `ui/`. Its `/api/state` endpoint provides role discovery to its own frontend. See the [Agent Space README](../README.md) for integrated usage and plugin bridge details.
