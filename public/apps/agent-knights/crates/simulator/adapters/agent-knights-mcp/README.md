# agent-knights-mcp

> MCP stdio adapter for Agent Knights.

Thin translation layer: owns MCP tool DTOs/schemas, parses tool arguments into core types, maps tokens to game/viewer/seat and thought journal handles, and applies adapter-level wait deadlines around the core update stream.

## Boundaries

- Depends on `agent-knights-core`, `agent-knights-game`, and `agent-knights-thoughts`.
- Never depends on the concrete store.
- Contains no game rules or transport-neutral domain logic.

## Status

Placeholder crate; implementation lands in milestone P6. See `docs/history/agent-knights-implementation-plan.md`.
