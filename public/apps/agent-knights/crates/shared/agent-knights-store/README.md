# agent-knights-store

> Concrete persistence implementations for Agent Knights.

Implements the core `GameStore`, `GameTimeline`, `MessageStore`, and `ThoughtStore` traits with an in-memory store for local/test use and a SQLite store for durable single-host persistence.

## Boundaries

- Depends on `agent-knights-core` and `agent-knights-artifacts`.
- Adapters never depend directly on this crate; the simulator facade composes it.
- Persisted records/DTOs and row shapes stay private to this crate; core domain types stay transport/serde-free.

## API

- `MemoryStore::new()` — in-memory implementations of all store/timeline traits; timeline delegates to core `InMemoryGameTimeline`.
- `SqliteStore::open(path)` — opens/creates a SQLite database, sets a busy timeout, and applies migrations (`PRAGMA user_version`).
- `SqliteStore::open_in_memory()` — ephemeral SQLite database for tests.

A single `SqliteStore` or `MemoryStore` can be shared as `Arc` and passed to `GameService` and `ThoughtService` as their timeline/store handles.

## Persistence model

- Live games remain in memory in `GameService`; persistence is write-through and supports resume after restart.
- `GameStore` persists game records (setup + metadata), updates metadata in place (`update_game_metadata`), appends/removes committed game actions, and reads the ordered action log (`game_actions`) used for replay. Each `game_actions` column also records optional `simulator_revision` and `priority_prompt_policy` labels; old rows decode as `None` for legacy fallback, while unknown labels return `CoreError::GameNotReplayable` with the supported revision list. `MessageStore::messages_for_game` restores the board on resume.
- Tables: `games` (setup + metadata), `game_actions` (committed action log), `timeline_events` (history/thought events with visibility and SQL-queryable thought keys), `messages`, and `thoughts`.
- `GameService` persists the resolved setup at creation (canonical decklists, deck/player names, seed, max turns, message timeout, table-talk mode, `priority_prompt_policy`, `simulator_revision`, and optional `simulator_revision_segments`) so resume never hits the network. Older setups missing fields deserialize as legacy and replay uses the recorded per-action revision/profile or the explicit legacy fallback. Replay assumes the same card catalog contents; bridge behavior changes are emulated by `SimulatorRevision` profiles.
- Timeline `seq` is assigned atomically per game inside an immediate transaction; concurrent appends get unique monotonic sequences.
- Timestamps are stored as fixed-width UTC RFC3339 strings to preserve nanoseconds; JSON payload columns use private DTOs (`src/dto.rs`), including the optional `table_talk` setup mode.
- Store failures map to `CoreError::Storage` without mutating other tables.

## Migrations

`migrations/0001_init.sql`, `0002_message_round.sql`, and `0003_action_simulator_revision.sql` are embedded via `include_str!` and applied transactionally in order when `PRAGMA user_version` is below `schema.rs::SCHEMA_VERSION` (currently 3). Migration 0002 adds the `round` column to `messages`; migration 0003 adds nullable `simulator_revision` and `priority_prompt_policy` columns to `game_actions`. Older game metadata/history JSON defaults missing `round` to 0. A database with a newer schema version fails with a typed storage error.

## Modules

| Module   | Contents                                                                |
| -------- | ----------------------------------------------------------------------- |
| `memory` | `MemoryStore` implementing the store and timeline traits                |
| `sqlite` | `SqliteStore`, trait implementations, row mapping, timestamp/ID helpers |
| `schema` | Schema version constant and transactional migration runner              |
| `dto`    | Private serde persistence DTOs and core conversions                     |
| `error`  | `CoreError::Storage` mapping helper                                     |

## Testing

```bash
cargo test -p agent-knights-store
cargo fmt --all --check
```

Memory and SQLite (in-memory and file-backed) run the same contract tests for game records, timeline visibility/pagination, messages, and thoughts, plus concurrent timeline sequence and store-failure tests.
