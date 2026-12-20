# agent-knights-game

> Game service and per-game handles for Agent Knights.

Owns `GameService` and `GameHandle`/viewer/seat handles, engine lifecycle, pending game actions, message board and message priority rounds, per-seat update streams, and game history wiring.

## Boundaries

- Depends on `agent-knights-core` and `agent-knights-mtg`.
- Must not depend on thoughts, adapters, concrete store, producer, or renderer.
- Message rounds are independent from the rules engine.

## Status

Placeholder crate; implementation lands in milestone P3. See `docs/history/agent-knights-implementation-plan.md`.
