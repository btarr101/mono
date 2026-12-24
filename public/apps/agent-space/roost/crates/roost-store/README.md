# roost-store

SQLite persistence for roost roles, tokens, messages, and deliveries.

`SqliteStore::open(path)` / `open_in_memory()` create the schema (`roles`, `tokens`, `messages`, `deliveries`) in WAL mode (5s busy timeout) and expose transactional operations used by `roost-broker`. The shared request/result types (`NewMessage`, `DeliveryMode::{Waking, NeedsHuman}`, `ClaimOutcome::{Messages, Empty, Revoked, InvalidToken}`, `DeliveryCounts`, `TokenStatus`, `SentMessage`) are defined here and re-exported from the prelude.

Operations:

- `assume_role` — revoke a role's previous active token, requeue its claimed-but-unacked deliveries, issue the new token.
- `token_status`, `revoke_token` (revoke + requeue claimed mail), `touch_token` (record host activity), `role_last_seen_at` (most recent token activity for a role), `expire_stale_tokens` (revoke tokens last seen before a cutoff and requeue their claimed mail), `insert_message` (broadcast `*` expands to `roles` rows at send time; rejects revoked tokens atomically), `message_hop_for_role` (only the sender or a recipient may reply to a message), `claim_unread`, `ack`, `read_messages` (ordered by message id), `recent_entries` (newest-first across roles for the dashboard), `unread_count`, `roles`, `delivery_counts`.
- `requeue_needs_human(role)` — flips held `needs_human` deliveries for that role back to `unread`, clearing claim fields, and returns the count.

One connection behind a mutex; each mutation (assume/takeover, send+deliveries, claim, ack, expire) is a single transaction. Tokens carry `issued_at` + `last_seen_at` (`open` migrates older stores by adding the column). `needs_human` deliveries stay in the table and are visible to reads/counts but never claimed by `claim_unread`; `requeue_needs_human` releases them.

`open(path)` takes an exclusive `fs2` lock on `<db file name>.lock` (e.g. `roost.sqlite3.lock`) next to the database and returns `StoreError::StoreInUse` if another process already holds it; the lock is released when the store drops. `open_in_memory()` takes no lock.

Tests in `tests/store.rs` (13) cover reopen/persistence, token revocation + requeue, broadcast/filtered reads, `needs_human` visibility, invalid state reporting, exclusive lock/refusal/reopen, in-memory lock-free opens, lock-file name collisions, `requeue_needs_human`, idle-token expiry with claim requeue, and tokens-table migration.
