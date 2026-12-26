# agent-knights-store

> Concrete persistence implementations for Agent Knights.

Implements the core `GameStore`, `GameTimeline`, `MessageStore`, `MessageAudioStore`, and `ThoughtStore` traits with an in-memory store for local/test use, a SQLite store for durable single-host persistence, and a Postgres store for the hosted deployment.

## Boundaries

- Depends only on `agent-knights-core`.
- Adapters never depend directly on this crate; the simulator facade composes it.
- Persisted records/DTOs and row shapes stay private to this crate; core domain types stay transport/serde-free.

## API

- `MemoryStore::new()` — in-memory implementations of all store/timeline traits; timeline delegates to core `InMemoryGameTimeline`.
- `SqliteStore::open(path)` — opens/creates a SQLite database, sets a busy timeout, and applies migrations (`PRAGMA user_version`).
- `SqliteStore::open_in_memory()` — ephemeral SQLite database for tests.
- `PostgresStore::connect(database_url)` — connects to an existing Postgres server through an async `sqlx::PgPool` (8 connections by default; `connect_with_max_connections` overrides the size) and applies migrations (`schema_migrations`).

A single `SqliteStore`, `PostgresStore`, or `MemoryStore` can be shared as `Arc` and passed to `GameService` and `ThoughtService` as their timeline/store handles.

## Persistence model

- Live games remain in memory in `GameService`; persistence is write-through and supports resume after restart.
- `GameStore` persists game records (setup + metadata), updates metadata and setup in place (`update_game_metadata`, `update_game_setup`), appends/removes committed game actions, and reads the ordered action log (`game_actions`) used for replay. Each `game_actions` column also records optional `simulator_revision` and `priority_prompt_policy` labels; old rows decode as `None` for legacy fallback, while unknown labels return `CoreError::GameNotReplayable` with the supported revision list. Row decoding and visibility scope selection are shared by SQLite/Postgres in `common.rs`. Persisted setup DTOs keep the legacy parallel arrays (`decks`, `deck_names`, `player_names`, `greetings`, `silent_seats`, `deck_sources`) and convert to/from per-seat core `SeatSetup` entries, validating array lengths and silent-seat bounds on read; metadata DTOs keep the flat `status`/`outcome`/`error` fields and convert to/from the closed core `GameTerminal`, rejecting inconsistent legacy rows. Setup decoding validates `RevisionProvenance`, rejecting a stored revision without a policy; history event DTOs persist optional `amount` and resulting `life` with serde defaults for old rows. `MessageStore::messages_for_game` restores the board on resume, and `MessageStore::message_page` serves both forward `after` pages and newest `latest` windows (returned oldest-to-newest) from Memory, SQLite, and Postgres.
- Tables: `games` (setup + metadata), `game_actions` (committed action log), `timeline_events` (history/thought events with visibility and SQL-queryable thought keys), `messages`, and `thoughts`.
- `GameService` persists the resolved setup at creation (canonical decklists, deck/player names, seed, max turns, message/action timeouts, table-talk mode, TTS enable/speed/instructions, `priority_prompt_policy`, `simulator_revision`, deck sources, optional `simulator_revision_segments`, and optional `lazy_priority_seats`) so resume never hits the network. Lazy seats are only valid on auto-pass revisions (`AutoResolveV1` or newer). Older setups missing fields deserialize as legacy and replay uses the recorded per-action revision/profile or the explicit legacy fallback. Replay assumes the same card catalog contents; bridge behavior changes are emulated by `SimulatorRevision` profiles.
- Timeline `seq` is assigned atomically per game from `timeline_sequences` inside the append transaction; concurrent appends get unique monotonic sequences, and removing events never reuses a sequence. `remove_events_after` deletes timeline and thought rows in one transaction. `ThoughtStore::record_thought` inserts the thought row and its `ThoughtRecorded` timeline event in one transaction and returns `ThoughtRecordOutcome::Recorded`, so `ThoughtService` does not dual-write across transactions. `GameTimeline::latest_thoughts` returns each seat's most recent thoughts (used by journal dedupe) from the same timeline rows.
- Timestamps are stored as fixed-width UTC RFC3339 strings to preserve nanoseconds; JSON payload columns use private DTOs (`src/dto.rs`), including the optional `table_talk` setup mode and algebraic `tts` narration setting (serde-defaulted for older rows).
- Store failures map to `CoreError::Storage` without mutating other tables.
- All store and timeline traits are async (`async_trait`). Postgres stores the same tables and payload DTOs as SQLite (timestamps remain fixed-width UTC RFC3339 text so ordering is identical). Timeline `seq` is assigned per game under `pg_advisory_xact_lock(hashtext(game_id))` so concurrent appends across pooled connections stay unique and monotonic. SQLite keeps `rusqlite` but offloads each operation to `tokio::task::spawn_blocking`, so file I/O never blocks an async worker thread.

## Migrations

SQLite migrations live in `migrations/*.sql` and are embedded via `include_str!` and applied transactionally in order when `PRAGMA user_version` is below `migrations.rs::SCHEMA_VERSION` (currently 5); `migrations.rs::MIGRATIONS` is the shared version list for both dialects. Migration 0002 adds the `round` column to `messages`; migration 0003 adds nullable `simulator_revision` and `priority_prompt_policy` columns to `game_actions`; migration 0004 adds `timeline_sequences` seeded from existing timeline rows; migration 0005 adds the content-addressed `message_audio` clip cache. Older game metadata/history JSON defaults missing `round` to 0. A database with a newer schema version fails with a typed storage error.

Postgres migrations live in `migrations/postgres/*.sql` with the same numbered versions. The runner takes a session advisory lock, records applied versions in `schema_migrations`, and applies each pending migration in its own transaction, so concurrent process startup is safe and reconnecting is idempotent. A database with a newer schema version fails with a typed storage error.

## Modules

| Module       | Contents                                                                         |
| ------------ | -------------------------------------------------------------------------------- |
| `memory`     | `MemoryStore` implementing the store and timeline traits                         |
| `sqlite`     | `SqliteStore`, trait implementations, and SQLite row mapping                     |
| `postgres`   | `PostgresStore` (sqlx `PgPool`), trait implementations, and Postgres migrations  |
| `common`     | Shared timestamp/ID helpers, visibility scope, and raw-row to domain conversions |
| `migrations` | Shared schema version and migration SQL list for SQLite and Postgres             |
| `schema`     | Transactional SQLite migration runner                                            |
| `dto`        | Private serde persistence DTOs and core conversions                              |
| `error`      | `CoreError::Storage` mapping helper                                              |

## Testing

```bash
cargo test -p agent-knights-store
cargo fmt --all --check
```

Memory and SQLite (in-memory and file-backed) run the same contract tests for game records, provenance round-trips, timeline visibility/pagination/remove-then-append sequences, messages, and thoughts (including atomic `record_thought` writing both tables), plus thought/timeline cleanup consistency, concurrent sequence, and store-failure tests.

The same contracts run against Postgres when `AGENT_KNIGHTS_TEST_DATABASE_URL` is set. Those tests truncate `games`, `game_actions`, `timeline_events`, `timeline_sequences`, `messages`, and `thoughts`, so point that variable at a disposable test database:

```bash
AGENT_KNIGHTS_TEST_DATABASE_URL=postgresql://agent_knights:password@127.0.0.1:5432/agent_knights_test \
  cargo test -p agent-knights-store
```
