# roost-core

Domain types, validation, and limits for Roost managed agents and notifications.

- `RoleName` — validated role address (1–64 ascii letters/digits/`-`/`_`; rejects `*` and path-like names). Roles are one-to-one with managed agents.
- `AgentId` (same slug rules), `Agent`, `NewAgent` — managed-agent identity, config, and `zed_thread_id` binding.
- `Notification`, `NewNotification`, `DeliveryBatch`, `BatchStatus` — durable agent notifications and coalesced delivery batches, with field and batch-size limits (`MAX_NOTIFICATION_*`, `MAX_BATCH_ITEMS`, `MAX_BATCH_BODY_BYTES`, `MAX_NOTIFICATION_ATTEMPTS`).
- Read limit constants: `DEFAULT_READ_LIMIT = 50`, `MAX_READ_LIMIT = 200`.

Depends on no other roost crate.
