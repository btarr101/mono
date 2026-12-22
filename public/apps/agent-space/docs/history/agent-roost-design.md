# Agent Roost — design

Status: proposal / pre-implementation
Scope: roost component under `public/apps/agent-space/crates/roost` (standalone bin at `bins/roost`).

## What it is

A local-first agentic development harness you hook up to Zed (or any MCP client)
as one MCP context server. Agent threads are ordinary, disposable contexts; they
_assume a role_, park on a blocking `wait_for_messages` tool call, and get woken
when another agent (or a human) sends mail to that role.

The mental model:

- **A role is an address and an interface, not a memory.** `dev-agent`,
  `designer`, `game-master` are names you can send to. The broker only stores
  roles, tokens, messages, and deliveries.
- **A thread is whoever is wearing the role right now.** It holds whatever
  context it holds. Kill it and the role's context is gone; a new thread assumes
  the role and reads the board (a separate thing) plus any queued mail. Anything
  worth keeping is written to the board or to mail.
- **Sleeping is a tool call.** Idle agents cost zero tokens and zero model calls;
  they are parked in a long-poll. A message landing for that role returns the
  call and the same turn continues with the same context.
- **Many threads/windows share one broker**, so roles and mailboxes are global to
  the project and takeover works across windows.

## What roost stays out of

Roost is a thin utility: roster + mailbox + wake. Non-goals:

- **No tool integrations or proxying.** Roost never wraps, proxies, or registers
  other MCP servers. A thread brings whatever Zed context servers are attached;
  a role charter may say which servers/tools it expects to have, but roost does
  not verify or gate them.
- **No board or notes storage.** Durable shared memory (notes, threads, handoff
  docs) stays in a separate board — files or its own MCP/app. Roost only stores
  addressed mail and its delivery state, and exposes `read_messages` as a mail
  log, not a document store.
- **No file watching in the broker.** The server has no filesystem knowledge; it
  only accepts mail. Watching files is a trigger producer that calls the same
  enqueue endpoint as any other producer (see below).
- **No per-component UI or HTTP API.** Roost is a stdio MCP library/process only;
  in-process callers use library methods. Control tower owns the one web UI and
  any human-facing HTTP endpoints (dashboard, notify, CLI).
- **No orchestration or scheduling.** No task graphs, no automatic spawning of
  threads, no policy about who should do what. A human tells a thread to assume a
  role; agents talk to each other through mail.
- **No context ownership.** The broker does not store conversations, only mail.
  Context lives in the thread and is disposable.

That keeps the component small enough to stay boring and lets a role be hooked to
any combination of MCP servers without touching roost.

## Composition and the control tower

Roost is a leaf: it must never depend on an aggregator or orchestrator. The
**control tower** crate sits next to roost's crates in the same agent-space
workspace and links them as libraries rather than talking to a roost process over
HTTP or proxying roost's MCP server:

- Control tower depends on `roost-core`, `roost-store`, and `roost-broker`,
  constructs the broker/store in-process, and exposes roost's tool handlers in its
  own MCP server. No child process, no stdio/HTTP proxy layer for library
  components.
- The control-tower dashboard reads broker and store state through their public
  methods (`list_agents`, `read_messages`, event subscriptions) in-process. The
  dashboard is just another caller of the library API.
- Components that exist only as external MCP servers can still be attached by
  control tower as namespaced children; library components skip that layer
  entirely.

The integration contract is therefore the public Rust API of the component crates
(`roost-core` traits, `roost-broker` methods and events), not any transport. The
standalone `roost` executable is just the stdio MCP composition over the same
library; control tower composes the crates in-process instead. Build control tower
alongside roost from the start so roost never grows a UI that would have to be
moved later.

One boundary to remember: an MCP server cannot make Zed open new threads or
attach context servers to them — that is a property of the Zed client. A control
tower that wants to _spawn_ agents and hand each one different MCP servers needs
to be an ACP agent / external runtime rather than a plain MCP context server.
That is a later project; roost does not need to change for it.

## Architecture

Standalone roost is one stdio MCP process: Zed spawns `roost` with the project
root as cwd, and the process builds the broker + SQLite store in-process and
serves roost's tools over MCP stdio. Zed launches one shared stdio server per
project, so every thread and subagent shares the same broker and waiter registry
— no HTTP, no port, no daemon, no auth surface.

```mermaid
flowchart LR
    Z[Zed threads] -->|MCP stdio| R
    subgraph R[roost process]
        M[rmcp stdio server + tool handlers]
        B[broker: roles, waiters, delivery]
        DB[(SQLite)]
        M <--> B
        B <--> DB
    end
```

- Pure local: no network listener and no port discovery. The only cross-boundary
  requirement is that the `roost` command Zed spawns runs on the same side as
  Zed's MCP process.
- Control tower composes the same crates in-process and is where any HTTP lives
  (browser dashboard, human/automation endpoints). Standalone roost is
  agent-facing only.

## File structure

```text
public/apps/agent-space/
├── Cargo.toml                       # single workspace: crates/*/* + bins/*
├── docs/history/agent-space-design.md
├── crates/roost/
│   ├── roost-core/                  # ids, role/token/message/delivery types, errors,
│   │                                #   Store and Notifier traits, limits, config
│   ├── roost-store/                 # SqliteStore: migrations, row mapping, queries
│   ├── roost-broker/                # Broker service: assume/takeover, send, wait/wake,
│   │                                #   ack/requeue, hop brake, read
│   └── roost-mcp/                   # rmcp stdio server: tool DTOs/schemas + instructions
└── bins/roost/                      # standalone stdio MCP server (Cargo.toml + main.rs)
```

Dependency direction: `roost-core` depends on nothing internal; `roost-store`
depends on core; `roost-broker` depends on core + store; `roost-mcp` depends on
core + broker + rmcp; `bins/roost` composes them. Every `roost-*` crate is a
library the control tower can depend on and compose in-process; the `roost` bin is
just the standalone stdio composition.

## Per-project state

```text
<project>/.roost/
├── roles/            # role charters as markdown: dev-agent.md, designer.md, ...
└── roost.sqlite3     # durable: roles, tokens, messages, deliveries
```

`assume_role("dev-agent")` returns the charter from `.roost/roles/dev-agent.md`
(or a minimal default if missing). That's what makes "assume dev-agent" a
one-liner: the charter carries responsibilities, skill pointers, and the loop
rules.

## Mail and triggers

Roost's only board-like state is **mail**:

- **Mail** — addressed to a role, has delivery state, wakes a parked waiter.
- **Triggers** — event sources that turn something happening outside an agent
  into mail. A trigger never decides anything and never calls a tool; it just
  enqueues a message from a synthetic sender. Delivery and waking are identical
  to agent mail.

**The message board is separate.** Durable shared memory — notes, threads, specs,
handoff docs — does not live in roost. It stays in whatever board you keep (for
now the markdown `message-board/` directory, later possibly its own MCP/app), and
agents read and write it with their own file or board tools. Roost's
`read_messages` is a mail log / catch-up for a fresh thread, not a document
store. The two meet only at the wake edge: if a board change should wake a role,
a producer script posts mail through the host's notify endpoint (control tower's
`control-tower notify` / localhost API).

Trigger sources:

- **External producers** — the host's notify endpoint: `control-tower notify --from NAME
--to ROLE --subject ... --body ...` or `POST /api/notify`, with a non-agent
  sender (no role token). A script, git hook, CI job, or another tool's watcher
  can wake a role without being an agent. The sender is a plain label, e.g.
  `watcher`, `ci`, `human`. Standalone roost has no external endpoint — run it
  under control tower when you want producer wakes.
- **A watch adapter, if we ship one** — a separate optional process, not part of
  the broker: `control-tower watch --from watcher --to qa 'crates/qa-input/**'`
  watches globs with `notify`, debounces, and calls `control-tower notify` for one
  coalesced message per burst: `subject: files changed`, body listing changed
  paths (no diff parsing — the role has its own file/terminal/git tools to
  inspect). It can also read `watch:` globs out of role charters. Mail queues if
  the role is offline and wakes it when it next parks.

Because the watcher is a client, not part of the server, it can be omitted
entirely and replaced by whatever producer fits: an `inotifywait` script, a git
hook, a CI job, or a different tool's watcher. The wake contract is unchanged —
post mail, waiter wakes.

**Self-armed triggers.** An agent can write its own producer script and run it
detached: poll `git log` for a new commit, wait for a build/test process to exit,
`sleep` until a deadline, watch a path with `inotifywait`, whatever. When the
condition fires it calls `control-tower notify --from <producer-label> --to <role> ...`.
No watcher feature is needed in roost for this; notify is the whole API.

Because mail is durable, arming has no race with parking: notify-then-park leaves
unread mail that the next `wait_for_messages` returns immediately; park-then-
notify wakes the parked waiter. Conventions: one-shot scripts that exit after
firing, a pidfile or label so re-arming is idempotent, producer labels namespaced
(e.g. `prod:watcher`) so a script can't post as a role name, and script cwd at the
project root so `control-tower` finds `.control-tower/server.json`.

Caveats for file watches: ignore `.roost/`, `target/`, `node_modules/`, and
similar noise; coalesce bursts so a save spree is one wake; scope globs to what
represents the role's _input_ (e.g. QA watches the source tree dev-agent owns)
so a role editing its own watched paths doesn't wake itself in a loop.

Everything else people might ask for is a trigger or a charter, not new core
machinery: a timer is a trigger that posts mail on a schedule; a QA handoff is a
charter sentence plus a file watch; the control tower dashboard is an ops view of
roles and mail, not the board.

## Domain model

- **Role** — validated `RoleName` (1–64 ascii letters/digits/`-`/`_`, no `*` or
  path characters) + charter path `.roost/roles/<role>.md`. A role does not have to
  be "online" to receive mail.
- **Token** — `rk1.<random>` returned by `assume_role`, stored hashed with the
  role it binds. Every mutating tool call carries it; `from` is derived from the
  token, never from model-supplied text. A new `assume_role` for a role revokes
  the previous token (takeover). Tokens carry `last_seen_at`: every
  authenticated call touches it, and a parked `wait_for_messages` heartbeats it;
  an unparked token idle longer than `token_idle_timeout_secs` (default 1h, `0`
  disables) is revoked on the next broker call and its claimed mail requeues, so
  a dead thread doesn't hold a role forever. "Online" is still the parked waiter,
  not token existence.
- **Message** — `id, from, to, subject, body, reply_to, hop, created_at`.
  `to` is a role name or `*` (broadcast expands to `roles` rows at send time,
  minus the sender; later roles don't get earlier broadcasts). Subject is 1–256
  bytes, body ≤ 16 KiB. `reply_to` must reference a message the sender authored or
  received; `hop` is parent hop + 1.
- **Delivery** — per message per recipient: `unread → claimed → acked`, plus
  `needs_human` for over-`max_hops` mail. Claimed deliveries carry the claiming
  token; unacked claimed deliveries are requeued if that token is revoked.
  `needs_human` deliveries never wake and are skipped by `wait_for_messages`; they
  show in `read_messages` (with state) and `list_agents` counts. Clearing/requeuing
  them is a human/control-tower action (no P1 tool yet).

SQLite tables mirror those. One connection behind a mutex; one process per store.

## Tool surface (MCP)

| Tool                                                | Behavior                                                                                                                                                                                                                                                                                                                                                                |
| --------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `list_roles()`                                      | Roles available to assume: valid `<role>.md` charters in `roles_dir` unioned with store-known roles, with `has_charter`, online, unread, in-flight, needs-human. Agents call this before `assume_role` to catch typos.                                                                                                                                                  |
| `assume_role(role)`                                 | Claim/take over a role. Validates `RoleName`. Revokes the prior token (its waiter returns `revoked`, its claimed-unacked mail requeues). Returns `{role, token, charter, unread_count}`. Call `list_roles` first to confirm the human's role name.                                                                                                                      |
| `wait_for_messages(token, timeout_ms?)`             | The sleep. Blocks server-side until mail for the role or revocation. `timeout_ms` optional; default `0` = wait indefinitely (set Zed's per-server `timeout` high enough that the client doesn't cut it). Positive values are clamped server-side to `MAX_WAIT_TIMEOUT_MS` (1h). A bounded timeout returns empty with a re-call hint. Marks returned deliveries claimed. |
| `send_message(token, to, subject, body, reply_to?)` | Enqueue mail + deliveries; wakes a parked waiter. Rejects empty/oversized subject/body and token-like text. Computes `hop` from a `reply_to` this role participated in; over `max_hops` (default 6) it is stored `needs_human` and does not wake.                                                                                                                       |
| `ack(token, ids)`                                   | Marks deliveries claimed by this token claimed→acked; already-acked/unknown ids are no-ops (idempotent). Rejected after revocation.                                                                                                                                                                                                                                     |
| `read_messages(token, {since_id?, limit?, query?})` | Mail log / catch-up for this role (not the board), ordered by message id. Includes `acked` and `needs_human` states. No effect on delivery state.                                                                                                                                                                                                                       |
| `release_role(token)`                               | Go off duty: revokes the token and requeues its claimed-unacked mail; a parked waiter wakes `revoked`. Mail waits for the next host.                                                                                                                                                                                                                                    |
| `list_agents()`                                     | Roles, online (parked), unread, in-flight, needs-human.                                                                                                                                                                                                                                                                                                                 |

Server `instructions` (and every charter) carry the loop discipline: handle the
whole batch, ack, reply with `send_message`, then call `wait_for_messages` again;
never end the turn until the human says stop; on timeout, re-call immediately.
Instructions also tell agents to call `list_roles` before `assume_role` and ask
the human when the name is missing or only close to an available role.

Message bodies reject token-like strings (`rk1.…`), same defense-in-depth as
Agent Knights' `seat_handle` redaction.

## Sleeping on a tool call

- `wait_for_messages` blocks in the server (a future in the waiter registry), so
  the model is not invoked and no tokens are spent while parked. When mail lands,
  the pending call completes and the same turn continues in the same context with
  the unread batch.
- The stdio MCP server is async and handles every thread in one process: N roles
  parked at once are N independent waiters, not a blocked server.
- Timeout: the goal is to park indefinitely. `wait_for_messages` defaults to
  `timeout_ms: 0` (wait until mail or revocation, no self-timeout), so an idle
  agent never does a re-park turn. Zed's client-side limit is
  `context_server_timeout` (seconds, default 60) with a per-server `timeout`
  override — set the per-server value very high (or use `0` if the plugin
  confirms 0 disables it; otherwise a huge number). If Zed still cuts the call
  client-side, it surfaces as a tool error and the charter says to re-call
  `wait_for_messages`. Bounded long-polls up to 120s are proven in Zed (Agent
  Knights clamps `get_game_updates` there); longer/open-ended pending is what
  the P0 spike checks. If long pending turns out unsafe, fall back to the
  longest safe bound: timeout returns
  `{"status":"timeout","messages":[],"next_step":"call wait_for_messages again now"}`
  — an empty return costs a full model turn over the whole context, so short
  polls are expensive.
- Loop discipline (server instructions + every role charter): after acking and
  replying, call `wait_for_messages` again; never end the turn until the human
  says stop; on timeout, re-call immediately.
- Cancellation: if the thread is stopped, the pending call drops (waiter removed,
  role stays claimed, mail queues). On takeover, the old waiter returns
  `revoked` and its claimed-but-unacked deliveries requeue for the new host.
  Without a takeover, the idle token expiry eventually revokes the dead host and
  requeues its claimed mail; dashboard/API polls trigger the sweep.
- Unverified until spiked: whether a prompt can be sent into a thread while its
  call is pending, and whether background threads keep running when switched away
  from.

## Wake / delivery semantics

- A message is enqueued with `unread` deliveries. If the recipient role has a
  parked waiter in the server process, it wakes with the whole unread batch
  (coalesced, one model turn).
- No waiter = offline; mail queues and is delivered when a thread next assumes
  the role and waits.
- Takeover revokes the old token, wakes its waiter with `revoked`, and requeues
  its claimed-but-unacked deliveries for the new host.
- `release_role` revokes the token, requeues its claimed-unacked deliveries, and
  wakes any parked waiter with `revoked`; queued mail waits for the next host.
- Dead host: if an agent dies without calling `release_role`, its role shows
  offline (waiters are in-memory) and its token expires after the idle timeout;
  expiry revokes it and requeues claimed-unacked mail. A new `assume_role`
  (takeover) does the same immediately.
- One process per project/store: waiters are in-memory, so a second roost process
  on the same `.roost/roost.sqlite3` would share durable mail but never wake the
  first process's waiters. Single-instance locking is deferred to P2/control tower.
- Restarting the roost process (or the control-tower process hosting it) loses
  in-memory waiters (their pending MCP calls return an error); SQLite keeps roles,
  tokens, messages and delivery state so agents can re-wait. Clients surface a
  clear "server restarted; call wait_for_messages again" error.

## Transport

MCP over stdio only (`rmcp` stdio transport). No HTTP listener, no port, no
client crate. Human-facing endpoints (dashboard, `tower notify`, CLI) belong to
control tower's localhost server, which calls roost's library methods in-process.

## Zed integration

`roost` is spawned by Zed as a stdio context server (cwd = project root). Set
Zed's per-server tool-call timeout (`timeout`, seconds) high enough to let a
parked call sit effectively forever (try `0` to see whether it disables the
timeout; otherwise use a huge number):

```json
{
    "context_servers": {
        "agent-roost": {
            "command": "cargo",
            "args": [
                "run",
                "--release",
                "--quiet",
                "--manifest-path",
                "public/apps/agent-space/Cargo.toml",
                "-p",
                "roost"
            ],
            "timeout": 3600,
            "remote": true
        }
    }
}
```

`context_server_timeout` (default 60s) is the global default; the per-server
`timeout` overrides it. A call cut client-side surfaces as a tool error, so the
charter still says to re-call `wait_for_messages`.

Allow-list the roost tools in Zed's tool permissions so autonomous threads don't
need per-call approval. Once the control tower exists, it is the single context
server registered in Zed and it links roost's library crates in-process; the
entry above is for standalone roost use. Role charters move into
`.roost/roles/`. The existing `message-board` skill stays with the separate board
and describes when to notify; roost's charter template carries the mail-loop
discipline.

## Milestones

- **P0 — spike.** AK's evidence only covers bounded long-polls (30s default,
  120s max; its `timeout_ms: 0` is a zero-duration return, not unbounded), so
  spike a local MCP tool that blocks for 2–5 minutes in a Zed thread: does a
  single pending call survive minutes, can a prompt still be sent into the thread
  while it's pending, what happens on cancel, do background threads keep running
  when switched away from? Also check whether a model reliably re-parks after an
  empty return (AK seats do, but only with explicit instructions). Confirms the
  one-shared-stdio-server-per-project assumption.
- **P1 — core + MCP.** Workspace, core/store/broker, tokens/takeover + idle
  expiry, send/wait/ack/read/list, `list_roles` discovery, `assume_role`
  charters, `roost` serving the tools over stdio MCP, and an e2e test with two
  roles.
- **P2 — control tower dashboard.** Built alongside in its own app; roost stays
  stdio-only and headless.
- **P3 — hardening.** Hop brake, token redaction, search over mail, restart/cancel
  handling, WSL/Windows docs.
- **P4 — integration.** Mono wiring: roost wake calls alongside the existing
  `message-board` (or a separate board MCP later), README + Zed setup docs.

## Testing

- `roost-core`: hop calculation, handle/token parsing, pure domain rules.
- `roost-store`: temp SQLite, migrations, delivery state transitions.
- `roost-broker`: tokio tests for wait/wake, batching, ack/requeue, takeover
  revocation, timeout, `needs_human`.
- `roost-mcp`: tool schema + argument mapping against a fake client.
- `bins/roost`: e2e — spawn `roost` as a stdio MCP server, drive two roles through
  tool calls, assert the parked waiter wakes; plus an MCP stdio smoke test.

## Open questions / risks

- **Zed pending-call tolerance** (P0). Proven: bounded long-polls up to 120s
  (Agent Knights clamps `get_game_updates` there) and the loop-on-timeout pattern.
  Unproven: a single call pending for minutes, or whether Zed queues/steers a
  prompt into a busy thread. If long pending is unsafe, default to a long bounded
  wait with a minimal `{"messages": [], "note": "re-call wait_for_messages now"}`
  return — an empty return re-sends the whole context to the model, so short polls
  are expensive. Define `timeout_ms: 0` as unbounded for roost only if the spike
  says Zed tolerates it.
- **Identity is a bearer token in model context.** Good enough locally; takeover
  revocation and redaction keep it from leaking into messages. If per-process
  identity ever matters, an adapter-side binding can come later.
- **Windows/WSL split.** Keep the `roost` command Zed spawns on the same side as
  Zed's MCP process; stdio avoids any network boundary.
- **One process per store.** Two roost processes on one `.roost/roost.sqlite3`
  don't share waiters; add a single-instance lock in P2.
- **Loop storms.** `max_hops` stops reply chains; per-role wake/rate limits are a
  later hardening option.
- **Broker restart** loses parked waiters; clients must re-call `wait_for_messages`
  (state is durable, waiters are not).
