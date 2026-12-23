# roost-plugin

Standalone Roost Control Tower runtime plugin. This process owns the Roost SQLite store and broker, serves the Roost API/SSE stream and bundled UI, and exposes the existing `roost__*` MCP tools through `POST /api/mcp/call` for the generic Control Tower MCP bridge.

The plugin binds loopback only and prints `CT_PLUGIN_READY 1 <port>` after binding. Its state path, roles directory, max hops, and idle-token timeout are configurable with `ROOST_STATE_PATH`, `ROOST_ROLES_DIR`, `ROOST_MAX_HOPS`, and `ROOST_TOKEN_IDLE_TIMEOUT_SECS`. Relative paths resolve from the Control Tower process working directory, preserving the existing `.roost/` state when launched from the Agent Space root.

The sample Control Tower manifest binds Roost to `127.0.0.1:8788`, the address used by the message-board plugin for notifications. See the parent Agent Space README for build and install steps.

Run package checks with `cargo test -p roost-plugin` from `public/apps/agent-space`.
