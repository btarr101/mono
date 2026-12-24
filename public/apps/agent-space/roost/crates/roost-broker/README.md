# roost-broker

In-process roost broker: roles, tokens, addressed mail delivery, blocking wake, and managed-agent orchestration.

The module also provides `AgentOrchestrator` (managed agents + notification delivery) and `ThreadHost` (generic boundary to a native thread host; `FakeThreadHost` for tests, `UnavailableThreadHost` when no Zed Agent Thread API is configured). `AgentOrchestrator` owns the `agents`, `notifications`, and `delivery_batches` lifecycle: lazy thread creation on first notification, single-flight prompt dispatch, busy-queue coalescing by `coalesce_key`, per-batch body/item caps, idempotent dedupe, turn-completion/failure/close handling, retry requeue, and `resolve_actor(thread_id)`.

`RoostBroker::new(store: SqliteStore, config: RoostConfig)` is cheap to clone and owns the waiter registry; `RoostBroker::with_shared_store(Arc<SqliteStore>, config)` lets a plugin share the same store with an `AgentOrchestrator`.

- `assume_role(role)` — claim/take over a role; returns token, charter (from `roles_dir/<role>.md`, else default), unread count. Takeover revokes the old token, wakes its parked waiter (`revoked`), and requeues its unclaimed mail.
- `wait_for_messages(token, timeout_ms)` — async. Parks the role (one waiter per role) and returns `WaitOutcome::Messages`, `Timeout`, or `Revoked`. `None`/`Some(0)` waits indefinitely; positive timeouts are clamped to `MAX_WAIT_TIMEOUT_MS` (1h) with `checked_add`. Returned mail is marked claimed. While parked, the token is heartbeated so idle expiry doesn't revoke a live host.
- `send_message(token, to, subject, body, reply_to)` — enqueues mail (or broadcast `*` over roles known at send time), wakes a parked recipient, increments reply hop; over `max_hops` deliveries are stored `needs_human` and do not wake. Rejects oversized subject/body (256 bytes / 16 KiB; subject may be empty and is trimmed), token-looking subject/body, and `reply_to` targets this role did not author or receive.
- `send_from_system(from, to, subject, body, reply_to)` — same delivery path for humans/producers (dashboard, scripts); the sender label can't collide with an existing role.
- `ack(token, ids)` — moves this token's claimed deliveries to `acked` (already-acked/unknown ids are no-ops).
- `read_messages(token, since_id, limit, query)` — this role's mail log ordered by message id, including `acked` and `needs_human`; does not change delivery state.
- `recent_entries(limit)` — newest-first mail across all roles for dashboards.
- `release_role(token)` — revokes the token, requeues its claimed-unacked deliveries, and wakes any parked waiter with `revoked`.
- `requeue_held(role)` — releases that role's held `needs_human` deliveries back to `unread`, wakes its parked waiter, and emits a state change (used by `POST /api/requeue`).
- `list_agents()` — per role: online (parked waiter), `gone_for_seconds` (None while parked; seconds since the waiter dropped, falling back to last token activity for a fresh broker), unread, in-flight, needs_human.
- `list_roles()` — roles available to assume: valid `<role>.md` charters in `roles_dir` unioned with store-known roles, each with `has_charter`, online, unread, in-flight, needs_human. Use before `assume_role` to catch human typos.
- `subscribe()` — `tokio::sync::broadcast` receiver notified on state changes (used by the dashboard SSE).

Token idle expiry: every authenticated call and parked-wait heartbeat touches `last_seen_at`; a token idle longer than `token_idle_timeout_secs` (default 1h, `0` disables) is revoked on the next broker call and its claimed-but-unacked mail requeues. A dead thread therefore stops being a live host without a manual `release_role`; a takeover is still immediate.

`needs_human` mail is visible via `read_messages`/`list_agents` and skipped by `wait_for_messages` until a human releases it with `requeue_held`. Run one broker/process per store: waiters are in-memory.

Tests in `tests/broker.rs` (15) cover parked wake + ack, takeover revocation, requeue of unacked mail, release, role-already-parked, hop-limit holding + needs-human read, requeue-held wake, broadcast, redaction/limits/reply validation, limit clamp + huge timeout, system-sender wake, role discovery from charters + store, idle-token revocation with claim requeue, parked-wait heartbeats, and the offline `gone_for_seconds` timer. `tests/orchestrator.rs` covers lazy/autostart thread creation, busy queue coalescing, dedupe, failure requeue/retry, stop, thread close, actor resolution, and unknown agents.
