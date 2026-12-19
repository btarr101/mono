# agent-knights-store

> Concrete persistence implementations for Agent Knights.

Implements the shared game, timeline, thought, message, and artifact storage traits (SQLite/file/in-memory) defined outside this crate.

## Boundaries

- Depends on `agent-knights-core` and `agent-knights-artifacts`.
- Adapters never depend directly on this crate; the simulator facade composes it.
- Persisted records stay private to this crate.

## Status

Placeholder crate; implementation lands in milestone P5. See `docs/history/agent-knights-implementation-plan.md`.
