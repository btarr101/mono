# agent-knights-simulator

> Simulator facade for Agent Knights.

Composes the game service, thought service, shared timeline, and persistence, and owns recording/snapshot orchestration for controller-driven Commander games.

## Boundaries

- Depends on `core`, `mtg`, `game`, `thoughts`, and `store`.
- Must not depend on adapters, producer, or renderer.
- Exposes services to adapters; does not own MCP or HTTP transport.

## Status

Placeholder crate; implementation lands in milestone P6. See `docs/history/agent-knights-implementation-plan.md`.
