# Roost + Control Tower — event-driven agent orchestration

Status: proposal; P1 orchestration core wired to a real `ZedThreadHost` client (discovery file, TCP/Unix socket, event driver, startup reconciliation); P2 dynamic plugin MCP tool discovery implemented (request context/actor resolution pending); P0 Zed fork branch `agent-thread-api` has the protocol crate, Unix/TCP adapter, WSL discovery mapping, and MCP `_meta["zed/thread_id"]` injection
Scope: `public/apps/agent-space` (Control Tower host, Roost, Message Board, new
File Watcher) plus a small Zed fork exposing a generic local thread API.

## What changes

Today Roost is a mail broker built around a parked tool call: an agent thread
calls `roost__wait_for_messages`, blocks server-side, and wakes when mail lands.
That works for a human-driven solo session, but it is the opposite of the target
model.

The target:

- Agents are **persistent native Zed threads**. Zed owns model execution,
  context windows, tools, permissions, and conversation persistence.
- Roost owns agent identity, configuration, and the `agent -> zed thread`
  mapping. It creates threads and **pushes** contextual prompts into them.
- Agents go idle when a turn completes. Nothing parks on a tool call to stay
  alive, and no agent polls or sleeps in a loop.
- File Watcher and Message Board emit durable notifications. Roost resolves the
  recipient agent to its Zed thread and delivers them as prompts.
- Busy agents absorb notifications into a queue. Roost never sends concurrent
  prompts into the same thread; queued items are coalesced into one digest when
  the thread is idle again.
- Control Tower remains the generic plugin host, MCP multiplexer, and dashboard
  shell. It learns nothing about agents, threads, or orchestration.

Non-goals: a central LLM coordinator or summarizer, conversation storage in
Roost, thread IDs stored or managed by File Watcher or Message Board, and
long-running blocking tool calls as a wake mechanism.

## System shape

```text
      +------------------------------ Zed (fork) ------------------------------+
      |  Agent Panel / Threads Sidebar                                        |
      |   [dev-agent thread]   [kiwi thread]   [human thread]                 |
      |            ^                 ^                                        |
      |            |  native thread state / send prompt (loopback HTTP + SSE) |
      |   +--------+-----------------+--------+                               |
      |   | Agent Thread API (local socket, generic; no Roost concepts)        |
      |   +----------------------------+--------------------------------------+|
      +--------------------------------|---------------------------------------+
                                       | discovery file + local socket (versioned RPC + events)
      +--------------------------------v---------------------------------------+
      | Control Tower host (stdio MCP + dashboard shell + plugin bridge)       |
      |   plugins: roost | message-board | file-watcher                        |
      +----+-------------------+--------------------+--------------------------+
           |                   |                    |
      Roost (plugin)     Message Board (plugin)   File Watcher (plugin)
      agent registry     posts/comments/mentions  watches / globs / debounce
      inbox + delivery   board API + UI           watcher API + optional UI
      thread-host client
```

## Ownership boundaries

| Component                     | Owns                                                                                                                                                                | Never owns                                                                      |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| Control Tower host            | plugin manifest, process lifecycle, generic MCP multiplexing, plugin-bridge grants, request context / actor-resolution hook, dashboard shell                        | agent identity, Zed thread IDs, queues, orchestration policy                    |
| Roost plugin                  | agent registry and config, `agent -> zed_thread_id` binding, notification inbox, coalescing, delivery state machine, prompt templating, agent lifecycle API/UI      | model or tool execution, transcripts, filesystem watching, board content        |
| File Watcher plugin           | watch subscriptions, filesystem monitoring, matching, debounce, recent-event log                                                                                    | Zed thread IDs, agent routing, prompts, delivery/coalescing                     |
| Message Board plugin          | posts, comments, subscriptions, human notification queue, board API/UI                                                                                              | Zed thread IDs, delivery/coalescing, prompts                                    |
| Zed (fork) + Agent Thread API | native thread lifecycle, model execution, context window, transcripts, thread activity events, prompt queue/steer; generic local thread management/spawning surface | agent roles/config, notification routing or coalescing, anything Roost-specific |
| Zed agent thread              | conversation, tool calls, edits; ends its turn when done                                                                                                            | deciding when it should next be woken                                           |

Roost is a deterministic router and scheduler. It calls no model; prompt
composition is templated text.

## Domain model (Roost)

### Agent

A managed agent is configuration plus a binding:

- `id` (`AgentId`): validated slug, 1–64 ASCII `[a-zA-Z0-9_-]`, unique. This is
  the identity tools use for attribution (e.g. `kiwi`).
- `display_name`, optional `role` (still refers to a charter in
  `.roost/roles/<role>.md`), optional inline `instructions`.
- `workspace`: project root the Zed thread opens in.
- `profile` / `model`: passed to Zed when creating the thread. These map to a
  Zed Agent profile/model; Roost stores only the names.
- `autostart`: create the thread at agent creation (otherwise lazily on first
  notification or `start_agent`).
- `zed_thread_id`: nullable, unique, opaque. **Only Roost stores this.**
- timestamps.

The `agents` table is the single source of truth for managed agent config. Role
charters stay as files and are read when building prompts; nothing is copied
into two places.

### Notification

The durable unit of "something happened that an agent may need to act on":

```json
{
    "id": 41,
    "agent_id": "kiwi",
    "source": "file-watcher",
    "kind": "files_changed",
    "title": "3 watched files changed under src/",
    "body": "- src/foo.rs (modified)\n- src/bar.rs (modified)\n- src/baz.rs (created)",
    "payload": { "watch_id": 7, "batch_id": "b-123", "paths": ["src/foo.rs"] },
    "coalesce_key": "watch:7",
    "dedupe_key": "watch:7:b-123",
    "created_at": "2026-12-23T18:00:00Z"
}
```

- `source` is the emitting plugin or `human` / `agent:<id>`.
- `title` + `body` are the bounded, human/model-readable rendering. Plugins
  render their own domain context so Roost stays agnostic to plugin logic.
- `payload` is bounded structured detail (refs for the UI/log, not for prompt
  rendering unless the plugin puts it in `body`).
- `coalesce_key` lets Roost merge pending items of the same kind (see below).
- `dedupe_key` makes plugin retries idempotent.

### Delivery batch

A coalesced group of notifications delivered to one thread in one prompt:

- `id`, `agent_id`, `created_at`, `dispatched_at`, `completed_at`, `attempt`,
  `status` (`pending | dispatched | completed | failed`), optional `zed_turn_id`,
  optional `error`.
- `delivery_batch_items(batch_id, notification_id)`.

Batches are durable so a Roost restart does not lose or double-deliver work.

### Derived runtime state

Runtime state is **not** persisted; it is derived from the binding plus thread
API events, and rehydrated on startup by querying the thread host:

```text
enum AgentRuntime {
  Unbound,                          // no Zed thread yet
  Starting,                         // create_thread in flight
  Idle,                             // thread exists, no prompt in flight
  Dispatching { batch_id },         // prompt accepted->in flight
  Busy { batch_id, turn_id? },      // turn running or awaiting tool confirmation
  Stopped,                          // deliberately stopped; queue still accepts
  Error { message },                // thread failed; batch retained for retry
}
```

`Busy` deliberately includes "awaiting confirmation": Roost must not pile
another prompt onto a thread that is blocked on a permission prompt. The thread
host reports the finer Zed state for the UI.

Legacy mail tables (`messages`, `deliveries`, tokens, waiters) remain for the
standalone `roost` binary and its blocking-wait mode. Managed agents use the
notification/batch path; `roost__send_message` from a managed agent maps to a
notification.

## Roost orchestration API

### Plugin-to-Roost operation: `notify` (extended)

Reuses the existing bridge operation name and envelope so
`message-board-plugin` keeps `invoke: ["roost"]`. The request keeps
`from`/`to`/`subject`/`body` and adds optional structured fields:

```json
{
    "from": "file-watcher",
    "to": "kiwi",
    "subject": "3 watched files changed under src/",
    "body": "- src/foo.rs (modified)\n...",
    "source": { "plugin": "file-watcher" },
    "kind": "files_changed",
    "payload": { "watch_id": 7, "batch_id": "b-123" },
    "coalesce_key": "watch:7",
    "dedupe_key": "watch:7:b-123"
}
```

Response: `{ "accepted": true, "notification_id": 41, "queue_depth": 2 }`.
Unknown `to` agents are rejected (or reported to the human) rather than
auto-creating an agent. `dedupe_key` duplicates return the existing
notification as accepted. Body limits reuse Roost's existing size caps.

Roost plugin operations exposed through the Control Tower bridge:
`state`, `list_roles`, `list_agents`, `notify`, `resolve_actor`.
`resolve_actor({thread_id}) -> {agent_id, role}` is the single lookup that maps
a Zed thread back to agent identity for Control Tower's actor resolver.

### MCP tools (managed mode)

Namespaced through Control Tower as today.

| Tool                                       | Behavior                                                                                                                                                                                           |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `roost__list_agents`                       | Extend the current DTO: identity, role, profile/model, thread binding status, derived runtime state, queue depth, last activity. No blocking fields.                                               |
| `roost__create_agent`                      | `{id, role?, instructions?, workspace?, profile?, model?, autostart?}`. Inserts config; if `autostart`, creates the Zed thread and seeds the charter/instructions prompt. Returns agent + binding. |
| `roost__update_agent`                      | Update config (profile/model/instructions/workspace). Takes effect on next thread creation or explicit restart.                                                                                    |
| `roost__remove_agent`                      | Stops delivery, drops pending notifications, unbinds; optionally archives the Zed thread through the bridge.                                                                                       |
| `roost__start_agent` / `roost__stop_agent` | Create/bind a thread or stop dispatch. Stop interrupts an in-flight turn only on explicit request; queued notifications stay until start.                                                          |
| `roost__send_to_agent`                     | Manual notification/prompt from the human or an agent (same inbox path; optional `interrupt`).                                                                                                     |
| `roost__read_notifications`                | Non-blocking catch-up: inbox items and batches for an agent.                                                                                                                                       |
| `roost__whoami`                            | Context-resolved identity, role, charter reference, runtime state. Useful after context compaction.                                                                                                |

Removed from managed-mode instructions: `assume_role`, `wait_for_messages`,
`ack`, `release_role`. Those stay in the standalone `roost` binary. Charters
for managed agents say explicitly: "Do not poll or wait for messages;
finish your turn and Roost will wake you."

### HTTP/API (plugin)

Existing `/api/notify`, `/api/state`, `/api/events`, `/api/requeue` stay, with:

- `GET /api/agents`, `POST /api/agents`, `DELETE /api/agents/{id}`,
  `POST /api/agents/{id}/prompt` for the dashboard and humans.
- `GET /api/agents/{id}/notifications` and batches for inspection.
- `/api/events` SSE carries typed JSON events instead of only `changed`:
  `agent.created`, `agent.removed`, `agent.state_changed`, `batch.queued`,
  `batch.dispatched`, `batch.completed`, `batch.failed`, `thread.bound`,
  `thread.lost`, `runtime.error`.
- `/api/notify` accepts the extended notification fields.

### Delivery engine

One in-process async driver per Roost plugin; no per-agent threads and no
blocking waits.

State transitions:

```text
enqueue(notification):
  insert notification (dedupe by dedupe_key)
  if agent is Unbound and (autostart or notification exists): start_agent
  if agent is Idle: try_dispatch(agent)

try_dispatch(agent):
  batch = coalesce_oldest_queued(agent)        // items/bytes capped
  if batch is empty: state = Idle; return
  state = Dispatching { batch.id }
  thread_host.prompt(thread_id, render(batch), client_request_id = batch.id)
    accepted            -> state = Busy (or wait for turn event)
    rejected "busy"     -> keep batch pending; wait for idle event
    transport/error     -> retry with backoff; state = Error

thread event "turn completed" / thread state -> Idle:
  complete current batch; state = Idle
  if queue non-empty: try_dispatch(agent)       // immediate next digest

thread event "turn failed":
  mark batch failed; requeue its notifications (attempt++);
  bounded retry with backoff, then stop and surface runtime.error

thread event "awaiting confirmation":
  keep Busy; emit state event for the dashboard; never send another prompt
```

Coalescing rules:

- **Single flight per agent.** Roost only sends when the thread is idle. It
  never relies on Zed's own prompt queue for ordering, and reconciliation on
  startup repairs any state divergence.
- **Merge pending duplicates.** While an agent is busy, pending notifications
  with the same `coalesce_key` merge: latest title/body, unioned payload (e.g.
  file-watcher paths), counts retained. File Watcher also debounces bursts
  before calling Roost; Roost's merge is the second layer.
- **Bounded digest.** A batch carries at most a fixed item count and byte
  budget (e.g. 32 items / 16 KiB). Overflow stays queued for the next turn.
- **Idempotent dispatch.** `client_request_id = batch.id` lets the thread
  API reject/replay safely; a lost response does not duplicate a prompt.
- **Startup reconciliation.** For every bound agent, query the thread host:
  `idle` + queue -> dispatch; `running`/`awaiting_confirmation` -> `Busy`
  (do not prompt); missing thread -> `Unbound` (recreate according to config);
  host unavailable -> keep queue, report `thread_host: unavailable`.

### Prompt composition

Initial thread creation prompt (built by Roost from agent config + charter):

```text
You are the agent `kiwi` (role: qa) in this workspace.

<charter / instructions>

Roost wakes you by sending a new prompt into this thread when something needs
attention. Handle the notification with your tools, then finish your turn.
Do not poll, sleep, or call wait_for_messages; idle is normal and Roost will
wake you again. Tools attribute your actions using this thread's agent identity.
```

Delivery prompt (one per batch):

```text
[roost] 2 pending notifications (batch 5e1c)

1) [message-board] mention in "Deck review" by dev-agent
   post #12, comment #34: "@kiwi can you check the QA checklist?"

2) [file-watcher] 3 watched files changed under src/
   - src/foo.rs (modified)
   - src/bar.rs (modified)
   - src/baz.rs (created)

Handle what needs action, then end your turn.
```

Zed keeps the full transcript; Roost only stores structured notifications and
batch bookkeeping.

## Control Tower plugin interface changes

Control Tower stays orchestration-agnostic; these are generic host changes.

### 1. Dynamic MCP tool discovery

Today `control-tower-mcp` hardcodes every `roost__*` / `message_board__*`
tool. Adding a plugin should not mean editing the host.

- Each plugin serves `GET /api/mcp/tools`:
  `{ "tools": [{ "name": "file_watcher__watch", "description": "...", "input_schema": { ... } }] }`
  with bounded count/size.
- `POST /api/mcp/call` keeps `{name, arguments}` and adds optional `context`.
- Control Tower validates that tool names are unique, prefixed with the
  plugin's namespace (`id` with `-` -> `_`, e.g. `file_watcher__`), and within
  limits. Its MCP server (`list_tools` / `call_tool`) aggregates descriptors
  from available plugins and routes calls by prefix.
- Unavailable plugins expose no tools; a plugin restart refreshes discovery.
- Existing plugins migrate their tool schemas to descriptors (Roost already
  has `schemars` DTOs; Message Board DTOs move next to its core types).

### 2. Request context and actor resolution

Stock Zed MCP tool calls carry no thread identity, which is why today every
tool needs an explicit agent/role name. The fork injects
`_meta["zed/thread_id"]` into every MCP `tools/call`. Control Tower turns that
into an opaque actor:

- Optional manifest root:
  `"actor_resolver": { "plugin": "roost", "operation": "resolve_actor" }`.
- For each MCP call with a thread id, the host invokes the resolver through the
  normal bridge and attaches
  `context: { "zed_thread_id": "...", "actor": { "agent_id": "kiwi" } }` to the
  target plugin's `/api/mcp/call`.
- Plugins treat `context.actor` as authoritative. A caller-supplied `agent` /
  `author` must be absent or equal; mismatches are rejected. Without context
  (stock Zed, scripts), plugins require an explicit `agent`.
- File Watcher and Message Board never see or store the thread id; they only
  receive `actor.agent_id`. Roost owns the thread mapping.

### Manifest

```json
{
    "actor_resolver": { "plugin": "roost", "operation": "resolve_actor" },
    "plugins": [
        {
            "id": "roost",
            "title": "Roost",
            "executable": "target/release/roost-plugin",
            "args": [],
            "ui_path": "/plugin/roost",
            "operations": [
                "state",
                "list_roles",
                "list_agents",
                "notify",
                "resolve_actor"
            ]
        },
        {
            "id": "message-board",
            "title": "Message board",
            "executable": "target/release/message-board-plugin",
            "args": [],
            "ui_path": "/plugin/message-board",
            "invoke": ["roost"]
        },
        {
            "id": "file-watcher",
            "title": "File watcher",
            "executable": "target/release/file-watcher-plugin",
            "args": [],
            "ui_path": "/plugin/file-watcher",
            "operations": ["state"],
            "invoke": ["roost"]
        }
    ]
}
```

Event sources push to Roost with a normal bridge invoke (`notify`); no new
event bus is needed in Control Tower. The host still only enforces manifest
operations/grants and forwards bounded JSON.

## Event contracts

### Plugin -> Roost: notification

See the JSON above. Rules:

- `to`, `from`, `source`, `kind` validated; `title`/`body` bounded (reuse Roost
  caps); `payload` bounded JSON.
- `dedupe_key` unique per recipient; repeated calls are idempotent.
- `notify` returns immediately after durably queueing; delivery is asynchronous.
- A plugin failure to reach Roost must not fail its own operation (e.g. a
  board post still succeeds); keep a bounded retry backlog or emit a health
  warning.

### Zed Agent Thread API -> Roost: thread events

Events carry `thread_id`, an instance epoch, and a monotonically increasing `seq` (replayable, with resync):

| Event                  | Payload                                                                                                          | Roost reaction                                         |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| `thread.created`       | `thread_id, state`                                                                                               | Bind if creation was requested here.                   |
| `thread.state_changed` | `thread_id, state` (`idle`, `running`, `awaiting_confirmation`, `failed`, `closed`), optional `turn_id`, `error` | Drive dispatch/queue and UI state.                     |
| `turn.completed`       | `thread_id, turn_id`                                                                                             | Complete batch, dispatch next queued batch or go Idle. |
| `turn.failed`          | `thread_id, turn_id?, error`                                                                                     | Fail/requeue batch with backoff, surface error.        |
| `thread.closed`        | `thread_id`                                                                                                      | Unbind; recreate on demand per config.                 |

Reconnect uses `Last-Event-ID`; after any reconnect or Roost restart, Roost
resyncs with `GET /v1/threads` and reconciles before dispatching.

### Roost -> dashboard: agent events (SSE)

Typed events listed under `/api/events` above. The Roost UI renders agents,
bindings, derived state, queue depth, recent batches, and errors; humans can
create/stop/prompt agents from it.

## File Watcher plugin

New independent Control Tower plugin. Suggested crates (mirroring the other
products):

```text
public/apps/agent-space/file-watcher/
├── crates/
│   ├── file-watcher-core/     # WatchId, WatchSubscription, ChangeKind, WatchBatch, validation
│   ├── file-watcher-store/    # SQLite subscriptions + recent events, lock file like other stores
│   ├── file-watcher-broker/   # watcher runtime: notify + globset matching, debounce/coalesce, change channel
│   └── file-watcher-plugin/   # HTTP/MCP endpoints, bridge notify to Roost, bundled UI
└── ui/                        # optional: watches + recent events
```

Owns filesystem monitoring and subscription state only. It has no
agent/thread table and never stores Zed thread IDs.

### MCP tools

| Tool                          | Input                                                                 | Behavior                                                                                                           |
| ----------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `file_watcher__watch`         | `{path, glob?, events?, ignore?, debounce_ms?, label?, agent?}`       | Register a watch. `agent` defaults to `context.actor.agent_id`; scripts/humans must pass it. Returns `{watch_id}`. |
| `file_watcher__update_watch`  | `{watch_id, glob?, events?, ignore?, debounce_ms?, enabled?, label?}` | Manage an existing subscription; only its owner (or human) may change it.                                          |
| `file_watcher__unwatch`       | `{watch_id}`                                                          | Remove the subscription and stop monitoring.                                                                       |
| `file_watcher__list_watches`  | `{agent?}`                                                            | List watches; actor-scoped unless human/context allows.                                                            |
| `file_watcher__recent_events` | `{watch_id?, limit?}`                                                 | Recent matching batches and their delivery status (debugging/UI).                                                  |

Validation/rules:

- `path` must resolve inside the workspace root; reject escapes and
  unsupported roots. `glob` uses `globset` relative to `path`; `events` is a
  subset of `created | modified | removed | renamed`.
- Default ignores: `.git/`, `target/`, `node_modules/`, `.roost/`,
  `.control-tower/`, `.worktrees/`, plus the Zed thread API discovery file.
- Debounce per watch (default ~750ms, clamped 100ms–10s). A burst becomes one
  batch: `{watch_id, agent_id, root, batch_id, changes:[{path, kind}], truncated, first_at, last_at}`.
- Bounded batch size and max watches per agent; overflow is truncated with a
  flag (agent can inspect the tree).
- On batch: bridge-invoke Roost `notify` with
  `source=file-watcher`, `kind=files_changed`, rendered path list in `body`,
  `coalesce_key="watch:<id>"`, `dedupe_key="watch:<id>:<batch_id>"`. Roost owns
  agent->thread routing and prompt delivery.
- Subscriptions persist in SQLite (same exclusive lock pattern). On startup the
  plugin reloads and re-arms them. Roost unavailability keeps a bounded unsent
  backlog with retry; it never blocks the watcher thread.
- Loops are a role/charter concern: agents should watch their input tree, not
  their own output tree. No automatic self-filtering.

## Message Board changes

Existing posts/comments/subscriptions/human queue stay. Changes:

- **Attribution**: when `context.actor` is present, `author` is implicit; a
  supplied `author` must match. Explicit `author` remains for stock Zed/scripts.
- **Wake path**: mentions, `@everyone`, and subscriber updates call Roost
  `notify` with the extended notification fields:
    - mention: `kind="mention"`, `payload={post_id, comment_id, author}`, body
      includes the excerpt and ids, `coalesce_key="board:post:<id>"`,
      `dedupe_key="board:comment:<comment_id>:<agent>"`.
    - subscriber: `kind="subscriber_update"`, same coalesce/dedupe shape with the
      comment id.
    - `@everyone` resolves recipients through Roost `list_agents` (not
      `list_roles`); unknown mentions are ignored and stay visible as text.
- **Human notifications** (`@human`) keep the dashboard bell; no Roost prompt.
- Board UI is unchanged; agents still read/write the board with board tools.

## Zed integration (fork)

### Why fork, and prior art

The fork lives at `public/apps/zed` (`https://github.com/btarr101/zed`, a fork of
`zed-industries/zed`) as a submodule alongside `public/apps/cargo-smart-release`.
The `agent-thread-api` branch adds `crates/agent_thread_api` (protocol) and
`crates/agent_ui/src/agent_thread_api.rs` (Unix-socket adapter), gated by
`agent.thread_api.enabled`, with a discovery file, idempotent prompt ledger,
thread lifecycle methods, cursor-based event polling, and `_meta["zed/thread_id"]`
injection for MCP tool calls.

Stock Zed 1.33 has no public way for an external process to create native Zed
Agent threads or send prompts into them: the CLI only opens files/URLs, MCP
context servers can only answer tool calls, extensions cannot drive the Agent
Panel, and ACP external agents are the reverse direction (the external agent
owns model execution, context, and persistence). Since the architecture
requires native Zed threads with Zed owning execution/context/persistence, the
fork adds a small, generic local control interface over the internal thread
entities already used by the Agent Panel.

There is already a proposed implementation of this boundary:

- zed-industries/zed PR **#65633** ("Zedlink/native agent remote control",
  closed after review; follow-up discussion **#49313**), and the
  `tjnull/zedlink` project with `patches/zed-native-agent-remote-control.patch`
  and the `tjnull/zed` fork branch `zedlink/native-agent-remote-control`.
- That work proves the source-level adapter over `agent`, `acp_thread`, and
  `agent_ui`: opt-in local private Unix socket, versioned and bounded method
  allowlist, explicit exposure, authoritative status snapshots plus ordered
  events, prompt submission with stable request IDs and dedupe, cancellation,
  approval resolution, and **creating a native thread in the configured
  project**. Application entity access is scheduled on Zed's application
  thread.
- Maintainer feedback asked for agreement on the integration boundary and a
  much smaller slice before another upstream PR. No generic thread
  management/spawning API exists upstream yet.

Our fork should lift that work into a **generic, Roost-agnostic local Zed
API** (working name: `agent_thread_api`, exposed by a protocol crate plus an
agent-host adapter). Drop the remote-control/mobile/gateway/product concepts:
no Roost types, no agent roles, no notification semantics, no transcript
editing UI. Any local tool can drive threads; Roost is just one client.

### Surface: local IPC, not HTTP or an extension

- Model the transport on ZedLink's protocol: versioned request/response plus
  ordered events over a private local socket (Unix domain socket; named pipe on
  Windows), owned by the **Zed agent host** process that owns threads and runs
  tools. This matters on Windows + WSL: the UI can run on Windows while the
  remote/agent host runs in WSL and spawns Control Tower, so the socket must
  live in the same host as the threads. A loopback HTTP facade can be added by
  a separate adapter if cross-host reachability requires it, but it is not the
  core boundary.
- Disabled by default via a setting (e.g. `agent.thread_api.enabled`), with
  per-process/workspace opt-in. No public listener, TLS, pairing, or device
  credentials inside Zed; external gateways remain separate.
- Discovery: a runtime file (mode 0600, gitignored) with socket path, random
  token, pid, protocol version, and workspace; stale entries are detected by
  PID/health. Requests are method-allowlisted, size-bounded, and versioned.
- Stable identities: Zed persists `thread_id`; submissions carry a
  `request_id` with an acceptance ledger for replay safety; events carry an
  `instance_id` epoch + `seq` for reconnect and resync.
- No model credentials cross the interface; no arbitrary shell/command
  execution; tool permissions and approvals stay native Zed behavior.

### Agent Thread API methods (minimal generic surface)

| Method                     | Purpose                                                                                                                                                                                  |
| -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `threads.list`             | List threads in the workspace with `thread_id`, title, workspace, state, active `turn_id`. Used for startup/reconnect reconciliation.                                                    |
| `threads.get`              | Current state: `idle \| running \| awaiting_confirmation \| failed \| closed`, optional `turn_id`/`last_error`.                                                                          |
| `threads.create`           | Spawn a native Zed Agent thread: `{workspace, title?, profile?, model?, instructions?, initial_prompt?, worktree?}` -> `{thread_id}`.                                                    |
| `threads.prompt`           | Submit a user message: `{thread_id, text, request_id, mode: "queue" \| "steer" \| "interrupt"}` -> `{thread_id, turn_id?, queued}`. Idempotent per `request_id`; rejects stale requests. |
| `threads.interrupt`        | Stop the current turn.                                                                                                                                                                   |
| `threads.archive`          | Archive a thread (never deletes transcripts).                                                                                                                                            |
| `threads.respond_approval` | Optional for later: resolve an identified pending approval with stale-decision protection. Not needed for the orchestrator MVP.                                                          |
| `events.subscribe`         | Ordered lifecycle events: `thread.created`, `thread.state_changed`, `turn.completed`, `turn.failed`, `thread.closed`, with replay/resync.                                                |

Behavior:

- Thread creation uses the same machinery as "New Thread" in the Agent Panel:
  it appears in the Agent Panel and Threads Sidebar, uses the requested
  profile/model, and runs with Zed's normal tools, MCP servers, permissions,
  and persistence. `instructions`/`initial_prompt` seed the charter; per-thread
  instructions are a small addition if not already expressible. This reuses
  the create-thread path prototyped in ZedLink.
- Prompts enter through the same native submission path as composer messages,
  so the user sees Roost's prompt in the thread UI, Zed queues/steers according
  to `mode`, and normal turn state events fire.
- The API adds **no persistence of agent identity**: it returns `thread_id`
  and state only. Roost stores the binding. Reconciliation queries
  `threads.list` / `threads.get`.
- Zed tool permissions stay Zed's. A thread in `awaiting_confirmation` is
  reported and treated as busy; Roost does not auto-approve. Profiles/agent
  config decide permission posture.
- For the orchestrator we only need thread lifecycle/status, create, prompt,
  interrupt, archive, and events. ZedLink's snapshot/transcript/project/Git/
  terminal/debugger surfaces are out of scope for this API slice.

### MCP context injection

In the fork, MCP `tools/call` requests from a thread include
`_meta["zed/thread_id"]`. Control Tower's dynamic MCP handler reads it and runs
the configured actor resolver (Roost `resolve_actor`) before forwarding to the
plugin, so board/watcher/roost tools know who is calling without tokens.
`rmcp` handlers need access to request metadata for this (a thin dynamic
`list_tools`/`call_tool` implementation replaces the current generated router,
which also enables dynamic plugin tools). Stock Zed falls back to explicit
`agent` arguments.

### Fork scope and upkeep

- Base the fork on the ZedLink integration branch/patch (pinned upstream
  revision) or port its narrow adapter, then strip remote-control exposure,
  gateway/mobile settings, project/Git/terminal/debugger surfaces, and the
  unrelated release-channel change that sank the first PR. Keep a small,
  feature-flagged (`agent.thread_api.enabled`) patch set: protocol crate,
  adapter module, agent-host startup hook, thread state event source, MCP
  metadata plumbing, and tests. No Zed storage schema change is required for
  the Roost mapping.
- Rebase periodically; keep the API protocol versioned so clients can report
  an incompatible fork. Upstreaming the thread-control surface is desirable
  but not on the prototype critical path; match the smaller-slice direction
  from discussion #49313.
- Without the fork API, Roost holds notifications durably and reports
  `thread_host: unavailable`; it does not regress to blocking wait loops.

## Example workflow (concrete)

1. Human calls `roost__create_agent {id:"kiwi", role:"qa", profile:"qa",
model:"gpt-5.3-codex", autostart:true}`. Roost inserts the agent, calls the
   Zed Agent Thread API `threads.create` with the QA charter as instructions, stores
   `zed_thread_id`, and the thread appears in the Threads Sidebar.
2. Kiwi's first turn completes; Zed emits `turn.completed`; Roost marks the
   agent `Idle`.
3. Kiwi calls `file_watcher__watch {path:"src", glob:"**/*.rs",
events:["modified","created"]}`. Control Tower resolves `_meta.thread_id ->
kiwi`, passes `actor.agent_id="kiwi"`, and the watcher stores a subscription
   owned by `kiwi`. No thread id is stored there.
4. A developer agent modifies `src/foo.rs`.
5. File Watcher debounces, builds a batch, and bridge-invokes Roost `notify`
   (`to:"kiwi"`, `source:"file-watcher"`, `kind:"files_changed"`).
6. Roost sees `kiwi` is `Idle`, coalesces a batch, and calls
   `POST /v1/threads/{kiwi}/prompts` with the rendered notification. Kiwi's
   thread is `Busy` while the turn runs.
7. While Kiwi works, the developer comments on a message-board post and
   mentions `@kiwi`. The board calls Roost `notify`; Roost queues it. Further
   file changes also queue.
8. Kiwi's turn ends (`turn.completed`). Roost completes the batch, immediately
   coalesces the queued board mention + watcher updates into one digest, and
   sends the next prompt.
9. Kiwi replies on the board (attribution is automatic from thread context) or
   updates watches. The turn ends; Kiwi is idle until the next event.

## Minimum viable implementation path

Build in this order; the fork API is the highest-risk item, so spike it
first while Roost is developed against a `ThreadHost` trait with a fake/test
implementation.

### P0 — Zed fork Agent Thread API spike

- Lift the ZedLink native adapter into the fork's generic `agent_thread_api`:
  create thread, send prompt, read state, list threads, lifecycle events,
  discovery file + token, MCP `_meta` thread id injection; strip
  remote-control/gateway/product concepts.
- Verify on the WSL/remote-host setup: create a thread in the project, prompt
  it through the local socket, observe `running -> idle`, confirm the prompt
  and transcript appear in Zed's Agent Panel as a normal thread.
- Freeze the protocol in a neutral crate/version module (no Roost naming) so
  both Zed and clients share types.

### P1 — Roost orchestration core

- Add the `ThreadHost` trait plus a client for the generic Zed Agent Thread
  API (protocol types in a neutral crate, not a Roost-specific Zed crate) and
  a fake host for tests. Rename the present waiter-driven path behind
  "standalone" so managed mode never parks.
- Add store migration: `agents`, `notifications`, `delivery_batches`,
  `delivery_batch_items`.
- Implement the delivery engine: queue, coalescing, single-flight, thread
  events, startup reconciliation, retry/backoff, idempotent dispatch.
- Add/replace MCP tools and HTTP routes; update the Roost UI to agents,
  bindings, state, queue, batches, errors, and human actions.
- Tests: delivery state machine with fake host (busy queue/coalesce, failure
  requeue, restart reconciliation, dedupe/idempotency), store migration.
- Dogfood: two agents that exchange notifications and wake each other; no
  `wait_for_messages` in charters.

### P2 — Control Tower generic plugin surface

- Dynamic MCP tool discovery (`GET /api/mcp/tools`) + generic dynamic MCP
  handler; migrate Roost and Message Board tool descriptors.
- MCP request context + `actor_resolver` manifest hook + `/api/mcp/call`
  `context`; add Roost `resolve_actor`; validate actor/author mismatch handling.
- Manifest loading/validation for `actor_resolver`; tests for routing,
  namespace validation, limits, and unavailable plugins.

### P3 — File Watcher plugin

- New workspace members: `file-watcher-core`, `-store`, `-broker`, `-plugin`
  (+ optional UI). Implement watch validation, persistence, debounce, glob
  matching, defaults/ignores, and batched `notify` to Roost.
- MCP tools: `watch`, `update_watch`, `unwatch`, `list_watches`,
  `recent_events`; actor-scoped authorization.
- Manifest entry; tests for matching/debounce/coalescing and restart re-arm;
  UI shows watches/events.
- Dogfood the full example workflow end to end.

### P4 — Message Board integration + hardening

- Board notifications use the extended contract and actor attribution; update
  `@everyone` to agents; keep human bell behavior.
- Hardening: bounded prompt/notification sizes, backlog caps, retry/backoff,
  thread API version mismatch handling, thread archived/deleted recovery, error
  surfacing in the UI, docs/README updates.
- Acceptance checklist:
    1. Two agents created -> two native Zed threads with distinct profiles.
    2. Watch registered by Kiwi; a file edit yields one prompt in Kiwi's thread.
    3. While Kiwi is busy, multiple edits + a mention coalesce into one
       follow-up prompt; no concurrent prompts.
    4. Board reply from Kiwi is attributed automatically; mentions/subscribers
       wake recipients through Roost.
    5. Restart Roost/Control Tower with a non-empty queue: binding and queue
       survive, no duplicate prompt, transcript stays in Zed.
    6. Agents idle normally between turns; charters contain no polling loop.

## Open questions / risks

- **Fork upkeep**: rebasing the ZedLink-derived thread API patch as Zed
  evolves; upstreaming the thread-control API would remove the fork from the
  critical path.
- **Host placement**: WSL/Windows split (UI vs remote agent host) and
  discovery-file visibility/permissions; decide whether the discovery file is
  project-local or in the agent-host data dir.
- **Autonomy vs permissions**: autonomous agents can stall in
  `awaiting_confirmation`; decide recommended profiles/permissions and how the
  dashboard surfaces blocked agents.
- **Busy semantics**: default queue everywhere; `interrupt` reserved for human
  actions. Decide whether "steer" is exposed for high-priority human prompts.
- **Notification payloads**: how much context a plugin should render inline
  vs let the agent read via tools; keep a consistent size budget.
- **Fork protocol versioning and auth**: discovery-file trust model on shared
  machines; token rotation on Zed API restart.
