# Agent Space — design

Status: proposal / pre-implementation
Scope: umbrella app at `public/apps/agent-space`.

## What it is

The amalgamation of local-dev agent tooling: every MCP server/component you use
for agentic development lives here as a library crate (with an optional standalone
stdio bin), and control tower composes them in-process behind one MCP server and
one web dashboard.

One Cargo workspace, one place to add a component, one executable to register in
Zed once control tower exists.

## Layout

```text
public/apps/agent-space/
├── Cargo.toml                       # single workspace: crates/*/* + bins/*
├── README.md                        # current contract: layout, setup, Zed config
├── .gitignore                       # target/, local runtime state
├── docs/history/
│   ├── agent-space-design.md        # this file
│   ├── agent-roost-design.md        # roost component (roles, mail, wake)
│   └── control-tower-design.md      # control tower (unified MCP + dashboard)
├── crates/
│   ├── roost/                       # agent-roost component
│   │   ├── roost-core/              # domain types, traits, errors, limits, config
│   │   ├── roost-store/             # SqliteStore: migrations + queries
│   │   ├── roost-broker/            # broker service: assume/takeover, send, wait/wake
│   │   └── roost-mcp/               # rmcp stdio server + tool handlers
│   └── control-tower/               # control tower: the composition crate
│       ├── control-tower-core/      # component registry, shared app state, health/status
│       ├── control-tower-mcp/       # unified MCP server (in-process tools + optional proxy)
│       ├── control-tower-web/       # dashboard: /api/*, SSE, embedded UI
│       └── control-tower-roost/     # glue: builds roost store+broker from config
├── ui/                              # single dashboard frontend (embedded by control-tower-web)
└── bins/
    ├── roost/                       # standalone roost stdio MCP server
    └── control-tower/               # unified stdio MCP server + dashboard
```

Workspace members:

```toml
members = ["crates/*/*", "bins/*"]
```

## How pieces fit

- **Components** (`crates/roost`, later `crates/board`, etc.) are libraries with a
  core/store/service/MCP-tool split. They never depend on control tower or on each
  other. Each may ship a standalone stdio bin under `bins/<component>/` for solo
  use.
- **Control tower** (`crates/control-tower`, bin `control-tower`) depends on
  component crates via workspace paths, constructs their services in-process,
  serves their tools from one MCP stdio server, and hosts the single web dashboard.
  It never ships a UI per component.
- **External MCP servers** that aren't built here can still be attached by control
  tower as supervised namespaced children via `.control-tower/control-tower.toml`;
  components that live in the workspace skip that layer.
- **Zed** registers one context server once control tower exists: `control-tower`
  over stdio. Until then, a component's own bin (e.g. `roost`) is registered
  directly.
- **State** stays per-component per-project: `.roost/` (roles, `roost.sqlite3`),
  `.control-tower/` (config, dashboard `server.json`), both gitignored.

## Adding a component

1. Add `crates/<name>/<name>-core`, `-store`, `-broker`/service, `-mcp` (one crate
   per concern, mirroring the `roost` layout).
2. Add an optional `bins/<name>/` standalone stdio MCP server.
3. Add a thin glue crate `crates/control-tower/control-tower-<name>/` (or a module
   in `control-tower-core`) that builds the service from config and hands control
   tower its `Arc` + events.
4. Add a dashboard panel in control tower's UI fed by the service's public methods.
5. If it already exists only as an MCP server: skip 1–4 and add it to control tower
   config as an external child.

## Design docs

- [`agent-roost-design.md`](agent-roost-design.md) — roles, tokens, mail delivery,
  blocking wake, triggers/producers.
- [`control-tower-design.md`](control-tower-design.md) — unified MCP server,
  dashboard shell, process model, milestones.
