# roost-plugin

Standalone Roost Control Tower runtime plugin. This process owns the Roost SQLite store, broker, and managed-agent orchestrator, serves the Roost API/SSE stream and bundled UI, and exposes the `roost__*` MCP tools (legacy mail plus managed agents) through `GET /api/mcp/tools` (descriptor catalog derived from `roost-mcp`'s tool router) and `POST /api/mcp/call` for the generic Control Tower MCP bridge.

The orchestrator currently uses `UnavailableThreadHost` until a Zed Agent Thread API client is wired in: managed-agent notifications are still stored/queued and the agent/thread state is visible, but no prompt is pushed until a host is configured. Agent endpoints: `GET/POST /api/agents`, `DELETE /api/agents/{id}`, `POST /api/agents/{id}/start|stop`; `POST /api/notify` accepts extended notification fields (`source`, `kind`, `payload`, `coalesce_key`, `dedupe_key`) and routes to the managed inbox when `to` is an agent, otherwise legacy mail. Bridge operations include `list_managed_agents` and `resolve_actor` (thread id -> agent identity).

The plugin binds loopback only and prints `CT_PLUGIN_READY 1 <port>` after binding. Its state path, roles directory, max hops, and idle-token timeout are configurable with `ROOST_STATE_PATH`, `ROOST_ROLES_DIR`, `ROOST_MAX_HOPS`, and `ROOST_TOKEN_IDLE_TIMEOUT_SECS`. Relative paths resolve from the Control Tower process working directory, preserving the existing `.roost/` state when launched from the Agent Space root.

Control Tower assigns Roost a loopback port at startup and injects the authenticated plugin-bridge configuration. Other plugins invoke Roost operations through that bridge; no fixed Roost port is required. The plugin starts the orchestrator with the shared SQLite store (one process/store lock). See the parent Agent Space README for build and install steps.

Run package checks with `cargo test -p roost-plugin` from `public/apps/agent-space`.
