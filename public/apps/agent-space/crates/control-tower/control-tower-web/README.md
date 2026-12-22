# control-tower-web

Dashboard HTTP server and embedded single-page UI for the control tower.

`ControlTowerWeb::new(broker).router()` serves:

- `GET /` — the embedded `ui/index.html` dashboard (roles table, mail log, send-as-human form).
- `GET /api/state` — `{agents, messages}` from the broker's public methods (`list_agents`, `recent_entries`).
- `GET /api/events` — SSE stream that signals state changes from the broker's event bus.
- `POST /api/notify` — human/producer mail: `{from?, to, subject?, body, reply_to?}` via `send_from_system` (default `from: human`; subject is optional).
- `POST /api/requeue` — `{role}` releases held `needs_human` deliveries for that role back to `unread` and wakes its waiter.

The UI is embedded with `rust-embed`; it never talks to components directly, only through these endpoints.
