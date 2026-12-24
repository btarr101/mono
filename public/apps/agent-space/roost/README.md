# Roost

Roost provides durable role state and mail delivery. The product owns its core, SQLite store, broker, MCP server, standalone executable, Control Tower runtime plugin, and plugin UI.

## Build and test

From `public/apps/agent-space`:

```bash
pnpm --dir roost/ui build
cargo test -p roost
cargo test -p roost-plugin
```

The `roost` executable is available as a standalone stdio MCP server (`cargo run -p roost`). Under Control Tower, the `roost-plugin` executable serves the plugin API and the UI built from `ui/`. See the [Agent Space README](../README.md) for configuration and integrated usage.
