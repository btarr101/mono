# roost-store

SQLite persistence for roost roles, tokens, messages, and deliveries.

`SqliteStore::open(path)` / `open_in_memory()` create the schema (`roles`, `tokens`, `messages`, `deliveries`) and expose transactional operations used by `roost-broker`:

- `assume_role` — revoke a role's previous active token, requeue its claimed-but-unacked deliveries, issue the new token.
- `token_status`, `revoke_token` (revoke + requeue claimed mail), `touch_token` (record host activity), `expire_stale_tokens` (revoke tokens last seen before a cutoff and requeue their claimed mail), `insert_message` (broadcast `*` expands to `roles` rows at send time), `message_hop_for_role` (only the sender or a recipient may reply to a message), `claim_unread`, `ack`, `read_messages` (ordered by message id), `recent_entries` (newest-first across roles for the dashboard), `unread_count`, `roles`, `delivery_counts`.

One connection behind a mutex; each mutation (assume/takeover, send+deliveries, claim, ack, expire) is a single transaction. Tokens carry `issued_at` + `last_seen_at` (`open` migrates older stores by adding the column). `needs_human` deliveries stay in the table and are visible to reads/counts but never claimed by `claim_unread`.
