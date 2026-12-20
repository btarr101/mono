# agent-knights-thoughts

> Seat-scoped private thought journal for Agent Knights.

Owns `ThoughtService` and `ThoughtJournal` for recording and reading agent notes keyed by `(game_id, seat)`, appending `ThoughtRecorded` entries to the shared game timeline.

## Boundaries

- Depends on `agent-knights-core` only.
- Must not depend on the game crate or other simulator/subsystem crates.
- Thoughts never touch game state or the message board.

## Status

Placeholder crate; implementation lands in milestone P4. See `docs/history/agent-knights-implementation-plan.md`.
