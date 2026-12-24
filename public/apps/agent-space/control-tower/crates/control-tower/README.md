# control-tower

Generic Control Tower composition root. It loads explicitly installed runtime plugins, forwards the existing namespaced MCP tools to those plugin processes, serves a dashboard shell with plugin iframe tabs, and shuts down all plugin children on exit. Roost and Message Board own their stores, APIs, notification logic, and UI in `roost-plugin` and `message-board-plugin`.

The plugin manifest defaults to `examples/control-tower-plugins/plugins.json` (`--plugin-manifest` / `CONTROL_TOWER_PLUGIN_MANIFEST`). Its executable paths target binaries under `target/release`, so build `control-tower`, `roost-plugin`, and `message-board-plugin` with `--release` before starting Control Tower. Run from the Agent Space root so the default manifest and executable paths resolve. See the parent Agent Space README for the complete commands.

Both `all` mode (default: stdio MCP plus dashboard) and `mcp` mode start the configured plugins. Roost and board state settings retain the `CONTROL_TOWER_*` flags/environment variables; the composition root forwards them to the matching plugin process. Relative store paths resolve from the Control Tower working directory, so start Control Tower from the Agent Space root to preserve `.roost/` and `.message-board/` data.
