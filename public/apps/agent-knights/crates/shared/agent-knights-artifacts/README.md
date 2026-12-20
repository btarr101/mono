# agent-knights-artifacts

> Versioned artifact schemas shared across Agent Knights subsystems.

Defines recording, episode script, snapshot, and animation timeline schemas with explicit visibility flags so simulator, producer, and renderer communicate through versioned artifacts.

## Boundaries

- Must not depend on subsystem crates.
- Producer and renderer consume artifacts instead of live simulator state.

## Status

Placeholder crate; implementation lands in milestone P10. See `docs/history/agent-knights-implementation-plan.md`.
