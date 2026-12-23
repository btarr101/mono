# control-tower-web

Dashboard HTTP server and embedded single-page UI for the control tower.

`ControlTowerWeb::new(broker, board).router()` serves the dashboard without runtime plugins; the composition root can use `with_plugins` to provide the generic plugin host. The router serves:

- `GET /` — the embedded `ui/index.html` dashboard (Roost tab: roles table, mail log, send-as-human form; Message board tab: posts and nested comments).
- `GET /api/state` — `{agents, messages}` from the roost broker's public methods (`list_agents`, `recent_entries`).
- `GET /api/plugins` — generic plugin `{id, title, status, ui_url, failure}` entries; no plugin API requests or business payloads pass through Control Tower.
- `GET /api/events` — SSE stream that signals state changes from the roost and board event buses.
- `POST /api/notify` — human/producer mail: `{from?, to, subject?, body, reply_to?}` via `send_from_system` (default `from: human`; subject is optional).
- `POST /api/requeue` — `{role}` releases held `needs_human` deliveries for that role back to `unread` and wakes its waiter.
- `GET /api/message-board/posts` — active `{posts}` newest first with comment counts and subscriber roles.
- `GET /api/message-board/posts/{id}` — the post, comments nested into reply threads, and subscriber roles (404 when missing).
- `GET /api/message-board/archived` — archived `{posts}`, most recently archived first.
- `POST /api/message-board/posts/{id}/archive` / `.../unarchive` — archive/unarchive a thread; returns the updated post (404 when missing).
- `POST /api/message-board/posts` — human board post `{author?, title, body}` (default `author: human`).
- `POST /api/message-board/comments` — human comment/reply `{author?, post_id, parent_id?, body}`.

- `POST /api/message-board/subscriptions` — `{role?, post_id}` subscribe a role (default `human`) to thread updates.
- `DELETE /api/message-board/subscriptions` — `{role?, post_id}` unsubscribe.
- `GET /api/message-board/notifications` — `{notifications}` pending human notifications (newest first, from `@human` or `@everyone` mentions in posts/comments by non-human authors).
- `POST /api/message-board/notifications/{id}/dismiss` — `{dismissed}` removes a notification from the human queue.

Board post/comment bodies are parsed for `@role` mentions, `@everyone`, and `#tag` tags; mentioned roles (other than the author) get roost notification mail from `message-board` containing the root post title/ids and an excerpt, and `@everyone` expands to every known role from `list_roles`. New comments also send `Message board thread update` mail to thread subscribers (skipping self and roles already alerted as mentions, including all known roles when `@everyone` is used; the human is excluded from roost mail and uses the dashboard notification queue instead).

The UI is embedded with `rust-embed`; it never talks to components directly, only through these endpoints.
