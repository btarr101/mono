# roost-core

Domain types, limits, and token helpers for the roost mail broker and managed agents.

- `RoleName` — validated role address (1–64 ascii letters/digits/`-`/`_`; rejects `*` and path-like names).
- `AgentId` (same slug rules), `Agent`, `NewAgent` — managed-agent identity, config, and `zed_thread_id` binding.
- `Notification`, `NewNotification`, `DeliveryBatch`, `BatchStatus` — durable agent notifications and coalesced delivery batches, with field and batch-size limits (`MAX_NOTIFICATION_*`, `MAX_BATCH_ITEMS`, `MAX_BATCH_BODY_BYTES`, `MAX_NOTIFICATION_ATTEMPTS`).
- `Message`, `MailboxEntry`, `DeliveryState` (`unread` → `claimed` → `acked`, plus `needs_human`).
- `new_token` (`rk1.<uuid>`), `normalize_token`, `token_hash` (SHA-256), `contains_token_like` (rejects pasted tokens in mail).
- `RoostConfig` (`roles_dir`, `max_hops`, `token_idle_timeout_secs`; `0` disables idle expiry) and limits: `MAX_SUBJECT_BYTES = 256`, `MAX_BODY_BYTES = 16_384`, `MAX_WAIT_TIMEOUT_MS = 3_600_000` (1h clamp for bounded waits), `DEFAULT_TOKEN_IDLE_TIMEOUT_SECS = 3_600` (1h), read limit default 50 / max 200.

Depends on no other roost crate.
