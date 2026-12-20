# agent-knights-web

> Future HTTP/SSE browser adapter for Agent Knights.

Will expose the simulator services over HTTP/JSON and stream updates to a browser UI, mapping URL/session tokens to core viewer and seat handles.

## Boundaries

- Depends on `agent-knights-core`, `agent-knights-game`, and `agent-knights-thoughts`.
- Never depends on the concrete store.
- Shares the same core contracts as the MCP adapter.

## Status

Placeholder crate; planned after the local MCP v1 slice. See `docs/history/agent-knights-implementation-plan.md`.
