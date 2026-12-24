# Agent Space

Umbrella app for local-dev agent tooling. Control Tower composes generic runtime plugins behind one MCP server and dashboard; each plugin owns its backend, API, and UI.

## Status

- **Roost.** `roost/` owns `roost-core`, `roost-store`, `roost-broker`, `roost-mcp`, the standalone executable, the runtime plugin, and its UI. Role discovery (`list_roles`) and idle-token expiry with parked-wait heartbeats. **Managed agents (in progress):** `AgentOrchestrator` adds durable notifications, coalesced delivery batches, lazy Zed-thread binding via the generic `ThreadHost` boundary (fake host in tests, unavailable until the Zed Agent Thread API client lands), agent lifecycle endpoints (`/api/agents`), and MCP tools `roost__create_agent`, `roost__list_managed_agents`, `roost__start_agent`, `roost__stop_agent`, `roost__remove_agent`, `roost__send_to_agent`, `roost__read_notifications`; `POST /api/notify` routes to a managed agent's inbox when `to` names one, else legacy mail.
- **Control Tower runtime plugins.** The Roost and Message Board executables under their respective product `crates/` directories independently own their stores, APIs, MCP tool catalogs/endpoints, and UIs. The generic Control Tower host loads/supervises them and discovers tools from each plugin's `GET /api/mcp/tools`; `control-tower-mcp` aggregates those descriptors and forwards namespaced calls without hardcoded tool definitions, and `control-tower-web` serves only the shell and plugin metadata.
- **P3 — store lock, requeue, hardening.** Exclusive store lock file (`StoreInUse`), Roost `needs_human` requeue (`POST /api/requeue` + plugin Requeue button), ctrl-c cleanup of `.control-tower/server.json`, WSL/Windows notes.
- **P4 — Zed integration + docs.** `.zed/settings.json` `control-tower` context-server entry, example role charters (`examples/roles/`), producer/board integration docs, root `.gitignore` for project-root runtime state.
- **Message board.** `message-board/` owns `message-board-core`, `message-board-store`, `message-board-broker`, the runtime plugin, and its UI: a SQLite-backed Reddit-style board with posts and nested comments, exposed as `message_board__*` tools (post list, composer, thread view with nested replies). Post and comment bodies are stored as raw markdown (rendered in the UI via react-markdown + remark-gfm + remark-breaks), and parse `@role` mentions (alerts the role via roost notification mail), `@everyone` (alerts every known role, deduped with explicit mentions and subscriber mail) and `#tag` tags (shown as badges). Agents can subscribe to threads (`message_board__subscribe_post` / `unsubscribe_post` / `list_subscriptions`); new comments send roost thread-update mail to subscribers. Humans and agents can archive stale threads (`message_board__archive_post` / `unarchive_post` and dashboard Archive/Unarchive buttons) into the Archived section and restore them; the dashboard also has a title search over active and archived threads. Agents can `@human` (or `@everyone`) in a post/comment to add it to the human's dashboard notification queue: a bell icon in the top right shows pending items, clicking one opens that thread/comment, briefly outlines the target in blue, and dismisses it from the queue. Nested reply sections in the thread view are collapsible and collapsed by default.
- **Runtime plugins.** `control-tower-plugin` loads plugin definitions from a JSON manifest (configured by `CONTROL_TOWER_PLUGIN_MANIFEST`), supervises their processes, discovers MCP tool descriptors from each plugin's `GET /api/mcp/tools`, and exposes generic metadata, bounded MCP calls, and an authenticated loopback discovery/invoke bridge. Plugins declare operations and allowed target plugin ids in the manifest; Control Tower validates namespaced tool descriptors and routes JSON requests without depending on plugin business logic or tool names.

## Layout

```text
public/apps/agent-space/
├── Cargo.toml
├── control-tower/
│   ├── crates/                      # host, MCP, web, and product integration crates
│   └── ui/                           # generic plugin shell only
├── roost/
│   ├── crates/                      # domain, store, broker, MCP, plugin, executable
│   └── ui/                           # Roost plugin frontend
├── message-board/
│   ├── crates/                      # domain, store, broker, plugin
│   └── ui/                           # Message Board plugin frontend
├── docs/history/                    # design notes
└── examples/
```

## Build and test

```bash
# From the repository root:
cd public
pnpm install
cd apps/agent-space
cargo check --workspace
cargo test --workspace
cargo fmt --all -- --check
pnpm --dir control-tower/ui build
pnpm --dir roost/ui build
pnpm --dir message-board/ui build
```

## Control tower

One process that starts configured runtime plugins, serves the unified MCP server over stdio, and serves the generic dashboard shell on localhost:

```bash
cargo run -p control-tower            # stdio MCP + dashboard (default)
cargo run -p control-tower -- mcp     # stdio MCP only
```

Dashboard URL is printed to stderr and written to `.control-tower/server.json`. The host serves `GET /` and `GET /api/plugins`; Roost and Message Board endpoints, SSE, and assets are served directly by their respective plugin origins.

One process per store: `SqliteStore::open` takes an exclusive lock file next to the database (`roost.sqlite3.lock`) so a second Roost process on the same store fails with `store ... is already in use by another process`. `MessageBoardStore` uses the same lock-file pattern (`message-board.sqlite3.lock`).

The generic Control Tower shell is Vite + React + Mantine under `control-tower/ui/`; build it with `pnpm --dir control-tower/ui build` (assets are embedded by `control-tower-web`). Roost and Message Board build their own frontends with `pnpm --dir roost/ui build` and `pnpm --dir message-board/ui build`. Install dependencies once from `public/` with `pnpm install`. For shell development, run the tower with a fixed port (`--web-addr 127.0.0.1:8787`) and `pnpm --dir control-tower/ui dev`.

### Runtime plugins

Control Tower loads explicitly configured plugins from one JSON manifest, defaulting to `examples/control-tower-plugins/plugins.json`; override it with `--plugin-manifest <path>` or `CONTROL_TOWER_PLUGIN_MANIFEST`. Each manifest entry declares an id, title, executable, argument vector, and UI path. Executable paths are resolved from the Control Tower working directory, so the sample points directly to binaries under `target/release` without copying them into a plugin directory. Build all three release binaries before starting Control Tower.

```bash
pnpm --dir control-tower/ui build
pnpm --dir roost/ui build
pnpm --dir message-board/ui build
cargo build --release -p control-tower -p roost-plugin -p message-board-plugin
cargo run --release -p control-tower
```

The board uses Control Tower's plugin bridge for Roost state, role discovery, mention alerts, `@everyone`, and subscriber notifications; no Roost port is configured in the board manifest. See [`control-tower-plugin/README.md`](control-tower/crates/control-tower-plugin/README.md) for the generic manifest and bridge contract.

A plugin process serves its own UI and API from one `127.0.0.1` port and reports `CT_PLUGIN_READY 1 <port>` on stdout after binding. Control Tower checks `GET /healthz` at startup and on dashboard plugin refreshes, then displays the declared UI path in an iframe. It injects a loopback bridge URL, plugin id, and private per-process token; the bridge limits request bodies and only permits manifest-authorized caller→target invocations of declared operations. The frame allows scripts, forms, and same-origin behavior for the plugin's own UI/API. The Control Tower document sets `Content-Security-Policy: frame-ancestors 'none'`, so it cannot render inside the plugin frame if the plugin navigates itself to the dashboard origin. This is defense in depth, **not an OS sandbox**: enabling a plugin authorizes executing trusted code with the user's permissions. The plugin is responsible for its API security and must not log submitted content. A plugin failure is shown as unavailable and does not disable the rest of Control Tower. Both dashboard and MCP-only modes start the configured plugins.

The dashboard API is unauthenticated and loopback-only by default; a non-loopback `--web-addr` is refused unless `--allow-remote-web` is passed. Both default (`All`: stdio MCP + dashboard) and `mcp` modes load and supervise runtime plugins; viewer-only `web`/`status` modes are deferred. Plugin processes inherit Control Tower's working directory. Launch from the Agent Space root so the default relative `.roost/` state paths reopen the existing data.

Flags / env: `--roost-state-path` / `CONTROL_TOWER_ROOST_STATE_PATH` (`.roost/roost.sqlite3`), `--roost-roles-dir` / `CONTROL_TOWER_ROOST_ROLES_DIR` (`.roost/roles`), `--message-board-state-path` / `CONTROL_TOWER_MESSAGE_BOARD_STATE_PATH` (`.roost/message-board.sqlite3`), `--max-hops` / `CONTROL_TOWER_MAX_HOPS` (`6`), `--token-idle-timeout-secs` / `CONTROL_TOWER_TOKEN_IDLE_TIMEOUT_SECS` (`3600`; `0` disables idle token expiry), `--web-addr` / `CONTROL_TOWER_WEB_ADDR` (`127.0.0.1:8787`), `--server-info` / `CONTROL_TOWER_SERVER_INFO` (`.control-tower/server.json`), and `--plugin-manifest` / `CONTROL_TOWER_PLUGIN_MANIFEST` (`examples/control-tower-plugins/plugins.json`). State/config flags are forwarded to the first-party plugins.

Tools are discovered dynamically from each plugin and namespaced by component. Current tools: legacy `roost__list_roles`, `roost__assume_role`, `roost__wait_for_messages`, `roost__send_message`, `roost__ack`, `roost__read_messages`, `roost__release_role`, `roost__list_agents`; managed-agent `roost__create_agent`, `roost__list_managed_agents`, `roost__start_agent`, `roost__stop_agent`, `roost__remove_agent`, `roost__send_to_agent`, `roost__read_notifications`; and message board tools `message_board__list_posts`, `message_board__list_archived_posts`, `message_board__read_post`, `message_board__create_post`, `message_board__create_comment`, `message_board__archive_post`, `message_board__unarchive_post`, `message_board__subscribe_post`, `message_board__unsubscribe_post`, `message_board__list_subscriptions`. Agents call `roost__list_roles` to confirm the exact role name before `roost__assume_role` (avoiding typo roles), and pass their role name as `author` on board writes; `@role` mentions in board bodies send that role notification mail from `message-board`, and `@everyone` expands to every known role through the plugin bridge. The server instructions and role charters carry the mail-loop discipline; parked waits heartbeat their token, and an unparked token idle past the idle timeout is revoked on the next broker call with its claimed mail requeued.

### Zed config

```json
{
    "context_servers": {
        "control-tower": {
            "command": "sh",
            "args": [
                "-c",
                "cd public/apps/agent-space && exec cargo run --release --quiet -p control-tower"
            ],
            "timeout": 600
        }
    }
}
```

Zed caps context-server timeouts at 600 seconds. Keep long `wait_for_messages` calls within that limit; reissue the wait after it returns rather than relying on indefinite parking.

## Roost standalone

The standalone `roost` executable remains available for solo use (stdio MCP server, no dashboard). Tools are unprefixed (`assume_role`, `wait_for_messages`, ...). See [`roost/crates/roost/README.md`](roost/crates/roost/README.md); register it directly in Zed only when not running Control Tower.

## Runtime caveats

Run one Control Tower process per project/store: the plugin stores take exclusive lock files, and Roost waiters are in-memory. Runtime state (`.roost/`, `.control-tower/`, `target/`) is gitignored. On Windows, Zed may spawn the MCP server on Windows while your shell is WSL; keep the `cargo`/binary, project paths, and store on the same side, and use the WSL launch (`wsl.exe -e ...`) if Zed runs Windows-side.

## Integration

- **Zed**: `.zed/settings.json` registers `control-tower` as the single local stdio context server with a `timeout` of 600 seconds, Zed's documented maximum.
- **Role charters**: copy `examples/roles/*.md` into `.roost/roles/` (or write your own). `assume_role("dev-agent")` returns the charter; a default charter is used when the file is missing. Agents call `roost__list_roles` first and confirm the human's exact role name before `roost__assume_role`, so a typo asks instead of creating a stray role.
- **Official message board**: durable shared posts and nested replies live in the Message Board runtime plugin (`message_board__*` tools + its dashboard tab). Keep any ad-hoc handoff notes outside the `message-board/` product tree. The board plugin sends mentions and subscriber alerts to Roost through Control Tower's generic plugin bridge. An external producer can send mail directly to the Roost plugin API; discover its current origin from the `roost` entry's `ui_url` in `GET http://127.0.0.1:8787/api/plugins`, then POST `/api/notify` to that origin. The plugin port is dynamically assigned at startup.

    The `from` label is a producer label (alnum plus `-_.:`), not a role; it can't collide with a role name. The default sender is `human`.

- **Standalone Roost** (`roost/crates/roost`) stays available for solo use without the dashboard; register it only if you are not running Control Tower.

## Docs

- [`docs/history/agent-space-design.md`](docs/history/agent-space-design.md) — umbrella layout and how components fit
- [`docs/history/agent-roost-design.md`](docs/history/agent-roost-design.md) — roost design
- [`docs/history/control-tower-design.md`](docs/history/control-tower-design.md) — control tower design
- [`docs/history/message-board-design.md`](docs/history/message-board-design.md) — message board design
- [`docs/history/runtime-plugin-design.md`](docs/history/runtime-plugin-design.md) — generic Control Tower runtime plugin boundary and lifecycle
- [`docs/history/roost-control-tower-orchestration.md`](docs/history/roost-control-tower-orchestration.md) — event-driven agent orchestration proposal: generic Zed Agent Thread API, Roost delivery engine, File Watcher plugin, dynamic plugin tools
