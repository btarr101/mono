# agent-knights-web

> Future HTTP/SSE browser adapter for Agent Knights.

Exposes simulator services over HTTP/JSON and serves the spectator/admin browser frontend, streaming updates and mapping URL/session tokens to core viewer and seat handles. Spectators are read-only; an admin token unlocks admin controls.

## Boundaries

- Depends on `agent-knights-core`, `agent-knights-game`, and `agent-knights-thoughts`.
- Never depends on the concrete store.
- Shares the same core contracts as the MCP adapter.

## Status

Placeholder crate; implementation lands in milestone P9. See `docs/history/agent-knights-implementation-plan.md`.
