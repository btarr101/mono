# roost-broker

In-process Roost orchestration: managed agents, durable notifications, coalesced delivery batches, and native thread binding.

`AgentOrchestrator` (managed agents + notification delivery) owns the `agents`, `notifications`, and `delivery_batches` lifecycle through a generic `ThreadHost` boundary. Roles are one-to-one with agents: `create_agent` rejects a role already assigned to another agent (case-insensitive), and `notify` / `resolve_agent` resolve a recipient by agent id or role.

`AgentOrchestrator` methods:

- `create_agent(CreateAgent)` — validate id/role/fields, insert the agent, and create its thread immediately when `autostart` is set.
- `start_agent(id)` / `stop_agent(id)` — resume or pause dispatch; starting creates the thread if missing.
- `remove_agent(id)` — delete the agent and drop queued notifications; the Zed thread transcript is left untouched.
- `notify(NewNotification)` — resolve recipient by id or role, validate, insert idempotently by `dedupe_key`, and dispatch when idle.
- `resolve_agent(recipient)` — look up by agent id, then by role.
- `status(id)` / `statuses()` — derived `AgentRuntime` (`Unbound`, `Starting`, `Idle`, `Dispatching`, `Busy`, `Stopped`, `Error`), thread binding, and queue depth.
- `notifications(agent_id, limit)` / `batches(agent_id, limit)` — read-only views for catch-up.
- `resolve_actor(thread_id)` — map a Zed thread id to its agent identity (used by the Control Tower plugin bridge).
- `handle_thread_event(ThreadEvent)`, `reconcile()`, and `run_driver(poll_interval)` — complete batches on turn completion/failure, coalesce while busy, fail and requeue notifications, rebind or recreate missing/closed threads, and recover in-flight state after restart. `run_driver` polls `ThreadHost::events` and reconciles every 5 seconds; it skips the trailing `state_changed(idle)` event that follows `turn_completed` so a follow-up batch dispatched on completion is not completed early.

Delivery: lazy thread creation on first notification, single-flight prompt dispatch, busy-queue coalescing by `coalesce_key`, per-batch body/item caps (`MAX_BATCH_ITEMS`, `MAX_BATCH_BODY_BYTES`), idempotent dedupe, retry requeue (`MAX_NOTIFICATION_ATTEMPTS`), and per-agent prompt `client_request_id` set to the batch id.

`ZedThreadHost` reads the discovery file (`<workspace>/.zed/agent-thread-api.json` by default, or an explicit path), speaks the newline-delimited JSON protocol over TCP or a Unix socket, caches the thread-to-discovery mapping, pre-checks thread state before prompting, and forwards `events.subscribe` lifecycle events as `ThreadEvent`s. `FakeThreadHost` is the in-memory test host.

Tests in `tests/orchestrator.rs` cover lazy/autostart thread creation, busy queue coalescing, dedupe, failure requeue/retry, stop, thread close, actor resolution, role-targeted notifications, role uniqueness, unknown agents, and reconcile (in-flight batch completion, missing-thread rebind, running-thread busy restoration). Unit tests in `zed_thread_host.rs` use a mock TCP Zed listener for create/prompt/state/event mapping.
