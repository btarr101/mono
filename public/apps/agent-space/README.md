# Agent Space

Umbrella app for local-dev agent tooling: every MCP server/component lives here as a library crate, and control tower composes them behind one MCP server and one dashboard.

## Status

- **P1 scaffold done for roost**: `roost-core`, `roost-store`, `roost-broker`, `roost-mcp`, and the standalone stdio server `bins/roost`.
- **Control tower**: design only (`docs/history/control-tower-design.md`); not scaffolded yet.

## Layout

```text
public/apps/agent-space/
├── Cargo.toml                       # workspace: members = ["crates/*/*", "bins/*"]
├── docs/history/                    # design notes (agent-space, roost, control-tower)
├── crates/roost/
│   ├── roost-core/                  # domain types, limits, config, token helpers
│   ├── roost-store/                 # SQLite persistence
│   ├── roost-broker/                # roles, mail delivery, blocking wait/wake
│   └── roost-mcp/                   # rmcp stdio server + tool DTOs
└── bins/roost/                      # standalone `roost` stdio MCP server
```

## Build and test

```bash
cd public/apps/agent-space
cargo check --workspace
cargo test --workspace
```

## Roost standalone

`roost` is a stdio MCP server. Zed spawns it with the project root as cwd; it opens the SQLite store and serves the roost tools.

```bash
cargo run -p roost
```

Flags / env:

| Flag                        | Env                             | Default                | Meaning                                                      |
| --------------------------- | ------------------------------- | ---------------------- | ------------------------------------------------------------ |
| `--state-path`              | `ROOST_STATE_PATH`              | `.roost/roost.sqlite3` | SQLite store (parent directory is created)                   |
| `--roles-dir`               | `ROOST_ROLES_DIR`               | `.roost/roles`         | role charters (`<role>.md`); falls back to a default charter |
| `--max-hops`                | `ROOST_MAX_HOPS`                | `6`                    | reply-chain depth before mail is held as `needs_human`       |
| `--token-idle-timeout-secs` | `ROOST_TOKEN_IDLE_TIMEOUT_SECS` | `3600`                 | idle time before an unparked token is revoked (`0` disables) |

Tools: `list_roles`, `assume_role`, `wait_for_messages`, `send_message`, `ack`, `read_messages`, `release_role`, `list_agents`. The server instructions and every role charter carry the mail-loop discipline (handle, ack, reply, re-park; never end the turn until the human says stop) and ask agents to call `list_roles` to confirm the exact role name before assuming it. Parked waits heartbeat their token; an unparked token idle past `--token-idle-timeout-secs` is revoked on the next broker call and its claimed mail requeues.

### Zed config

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
            "timeout": 86400,
            "remote": true
        }
    }
}
```

Raise `timeout` (seconds; Zed's global default is `context_server_timeout: 60`) so `wait_for_messages` can park indefinitely instead of being cut at 60s.

Run one `roost` process per project/store. Waiters are in-memory, so a second process on the same `.roost/roost.sqlite3` (another window or a second binary) would share durable mail but never wake the first process's parked roles; single-instance locking is tracked for P2/control tower. Runtime state (`.roost/`, `.control-tower/`, `target/`) is gitignored.

## Docs

- [`docs/history/agent-space-design.md`](docs/history/agent-space-design.md) — umbrella layout and how components fit
- [`docs/history/agent-roost-design.md`](docs/history/agent-roost-design.md) — roost design
- [`docs/history/control-tower-design.md`](docs/history/control-tower-design.md) — control tower design
