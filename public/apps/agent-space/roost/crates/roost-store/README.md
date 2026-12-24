# roost-store

SQLite persistence for Roost managed agents, notifications, and delivery batches.

`SqliteStore::open(path)` / `open_in_memory()` create the schema (`agents`, `notifications`, `delivery_batches`) in WAL mode (5s busy timeout). Legacy `deliveries`, `messages`, `tokens`, and `roles` tables are dropped on init when opening an older database. `agents.zed_thread_id` is unique; a partial unique index enforces one-to-one roles (`lower(role)` where `role IS NOT NULL`); notifications dedupe on `(agent_id, dedupe_key)` when a dedupe key is set.

Operations:

- Agents: `insert_agent` (returns `StoreError::RoleInUse` when the role is already assigned), `list_agents`, `find_agent`, `find_agent_by_role` (case-insensitive), `find_agent_by_thread`, `set_agent_thread`, `delete_agent` (removes the agent, its notifications, and its batches).
- Notifications and batches: `insert_notification` (idempotent by `dedupe_key`), `notifications_for_agent`, `unbatched_notifications`, `queue_depth`, `pending_batch`, `in_flight_batch`, `create_batch` (consumed vs rendered items), `mark_batch_dispatched`, `complete_batch`, `fail_batch` (requeues notifications with `attempts + 1`), `batch_notifications`, `list_batches`.

One connection behind a mutex; mutations run transactionally. `open(path)` takes an exclusive `fs2` lock on `<db file name>.lock` (e.g. `roost.sqlite3.lock`) next to the database and returns `StoreError::StoreInUse` if another process already holds it; the lock is released when the store drops. `open_in_memory()` takes no lock.

Tests in `tests/store.rs` cover reopen/persistence, role uniqueness, notification dedupe, batch lifecycle, agent deletion, exclusive locking, and in-memory opens.
