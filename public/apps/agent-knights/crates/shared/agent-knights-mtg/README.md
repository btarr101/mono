# agent-knights-mtg

> Magic: The Gathering domain support for Agent Knights.

Owns card catalog/sync, deck import and validation, and the typed Ironsmith engine bridge.

## Boundaries

- Depends only on `agent-knights-core` among shared crates.
- Must not depend on simulator services, adapters, producer, renderer, or concrete stores.

## Status

Placeholder crate; implementation lands in milestone P2. See `docs/history/agent-knights-implementation-plan.md`.
