# Roost

Roost manages push-based agents. Each managed agent is one persistent native Zed thread, and each agent may carry one role (roles are one-to-one with agents). The product owns its core, SQLite store, broker, MCP server, Control Tower runtime plugin, and plugin UI.

## Build and test

From `public/apps/agent-space`:

```bash
pnpm --dir roost/ui build
cargo test -p roost-core -p roost-store -p roost-broker -p roost-mcp -p roost-plugin
```

Under Control Tower, the `roost-plugin` executable serves the plugin API and the UI built from `ui/`. See the [Agent Space README](../README.md) for configuration and integrated usage.
