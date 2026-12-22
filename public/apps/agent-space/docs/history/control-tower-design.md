# Control Tower — design

Status: proposal / pre-implementation
Scope: control tower under `public/apps/agent-space/crates/control-tower` (bin at `bins/control-tower`), beside roost in the same workspace.

## What it is

The single thing Zed talks to and the single web UI you look at. Control tower
sits beside the component crates and composes them in-process as libraries.

Two jobs:

1. **One MCP server for all the tools.** Control tower is registered in Zed as
   the context server. For components that are library crates (starting with
   roost) it constructs their services in-process and exposes their tool handlers
   directly in its own MCP server. External MCP servers that aren't library crates
   can still be attached as namespaced children (`message_board__...`) through a generic
   proxy. Zed sees one server; adding a capability is wiring another component,
   not standing up another context server.
2. **One dashboard for everything.** Control tower's web backend reads each
   component's state through that component's public library API — broker/store
   methods and event streams, in-process. One UI shell renders a panel per
   component (roost roles/parked waiters/mail, board notes, ...). No component
   ships its own web UI; components stay headless.

Control tower owns only configuration and wiring. State lives in the components,
which never depend on control tower.

## Process model

One executable `control-tower`. MCP runs over stdio (Zed spawns it); HTTP exists
only for the browser dashboard and human/automation entry points (CLI, notify),
served by the same process on localhost.

```text
control-tower                # stdio MCP + dashboard HTTP server in one process (default)
control-tower mcp            # stdio MCP only (no web)
control-tower web            # dashboard only: attaches to a running control-tower's HTTP API
control-tower status         # component health, tool counts (via the running control-tower)
```

`control-tower` is the Zed entry: Zed spawns it as a stdio context server with the
project root as cwd; the process owns the components and also binds a localhost
port for the dashboard (port written to `.control-tower/server.json`). Zed launches
one shared stdio server per project, so every thread/subagent shares the same
component instances. Inside the process components are constructed directly — e.g.
`RoostBroker::new(SqliteStore::open(...))` — and shared between the MCP handler
and the web handlers via `Arc`.

`control-tower web` is only a viewer/control surface attaching to the running
control-tower's HTTP API; it never owns components itself (a second writer would
break wake).

## Configuration

Project-local config at `.control-tower/control-tower.toml`:

```toml
[components.roost]
enabled = true

# external MCP server that has no library crate yet (optional)
[components.board]
enabled = true
transport = "stdio"
command = "board-mcp"
args = ["--serve"]
```

Library components are linked at compile time and just need to be enabled /
configured (paths to state, limits). External components are spawned children
with namespaced tools and supervised; a child going down degrades its tools to an
error rather than taking control-tower down.

## Integration contract

- **Library components** expose public crate APIs: core types/traits, a service
  (broker-style) with async methods and an event/subscription channel, and an MCP
  tool-handler layer that takes the service. Control tower depends on those
  crates via workspace dependencies (e.g. `roost-core`, `roost-store`,
  `roost-broker`, `roost-mcp`) and wires them into its own MCP server and web
  handlers. No HTTP, no child process, no proxy for these.
- **External components** stay behind their MCP server or HTTP API and are
  optionally proxied with a name prefix.
- Components never depend on control tower.

## File structure

```text
public/apps/agent-space/                     # shared workspace root
├── Cargo.toml                               # single workspace: crates/*/* + bins/*
├── docs/history/control-tower-design.md
├── crates/control-tower/
│   ├── control-tower-core/                  # component registry, config, shared app state,
│   │                                        #   health/status DTOs, errors
│   ├── control-tower-mcp/                   # rmcp server: in-process roost tool handlers +
│   │                                        #   optional namespaced proxy for external MCP children
│   ├── control-tower-web/                   # axum server for the dashboard: /api/*, SSE, embedded UI;
│   │                                        #   reads component services directly (no /mcp; MCP is stdio)
│   └── control-tower-roost/                 # wiring: builds roost store+broker from config,
│                                            #   exposes its service + event stream to control-tower
├── ui/                                      # single dashboard frontend
└── bins/control-tower/                      # single executable: default (stdio MCP + web) | mcp | web | status
```

`control-tower-roost` is thin glue (construct store/broker, hand back `Arc` +
events), so roost's crates don't need to know about control tower. More components
add a matching glue crate or a small module in `control-tower-core`.

## Milestones

- **T0 — in-process roost.** `control-tower` builds the roost store + broker
  in-process, registers only control tower in Zed (stdio MCP), and serves
  `roost__list_roles` / `roost__assume_role` / `roost__wait_for_messages` /
  `roost__send_message` / `roost__ack` / `roost__read_messages` /
  `roost__release_role` / `roost__list_agents` from the shared service. Proves
  the library composition and that wake works through control tower.
- **T1 — dashboard shell.** `control-tower` serving the UI on localhost from the
  same process; `control-tower-web` reads the same `Arc<RoostBroker>` for roles,
  parked/online, mail log, in-flight/needs-human, and subscribes to its event
  stream; send-as-human action and `POST /api/requeue` for held `needs_human`
  mail.
- **T2 — second component.** Wire a board component (library or external proxy)
  through the same registry; generic health panel; child restart/backoff for
  external components.

## Boundaries / open questions

- **Namespacing style**: `roost__assume_role` vs `roost_assume_role` — pick one
  and keep it stable; tool-name length limits matter in some clients.
- **Single-owner process**: control tower is one stdio MCP process (Zed's shared
  per-project server) that owns the components; the dashboard HTTP server lives in
  that same process, so there is no daemon.
- **Workspace deps**: control tower depends on component crates via workspace
  paths; keep component libs free of binary-only deps so its build stays lean.
- **Auth**: localhost only by default; same optional bearer-token story as roost.
