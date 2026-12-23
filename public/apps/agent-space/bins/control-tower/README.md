# control-tower

Generic Control Tower composition root. It loads explicitly installed runtime plugins, forwards the existing namespaced MCP tools to those plugin processes, serves a dashboard shell with plugin iframe tabs, and shuts down all plugin children on exit. Roost and Message Board own their stores, APIs, notification logic, and UI in `roost-plugin` and `message-board-plugin`.

The plugin manifest defaults to `examples/control-tower-plugins/plugins.json` (`--plugin-manifest` / `CONTROL_TOWER_PLUGIN_MANIFEST`). Its executable paths target binaries under `target/debug`, so build `roost-plugin` and `message-board-plugin` before running Control Tower. See the parent Agent Space README for the complete commands.

Both `all` mode (default: stdio MCP plus dashboard) and `mcp` mode start the configured plugins. Roost and board state settings retain the `CONTROL_TOWER_*` flags/environment variables; the composition root forwards them to the matching plugin process. Relative store paths resolve from the Control Tower working directory, so start Control Tower from the Agent Space root to preserve `.roost/` data.
