# control-tower

Unified local MCP server + dashboard for agent-space.

```bash
cargo run -p control-tower            # stdio MCP + dashboard (default)
cargo run -p control-tower -- mcp     # stdio MCP only
```

The process builds the roost store + broker in-process and shares it between the MCP handler and the dashboard. The dashboard URL is written to `.control-tower/server.json` (or `--server-info`) and printed to stderr. The file is removed on clean exit (including ctrl-c); a hard kill can leave it behind, but the next start overwrites it.

| Flag                        | Env                                     | Default                      |
| --------------------------- | --------------------------------------- | ---------------------------- |
| `--roost-state-path`        | `CONTROL_TOWER_ROOST_STATE_PATH`        | `.roost/roost.sqlite3`       |
| `--roost-roles-dir`         | `CONTROL_TOWER_ROOST_ROLES_DIR`         | `.roost/roles`               |
| `--max-hops`                | `CONTROL_TOWER_MAX_HOPS`                | `6`                          |
| `--token-idle-timeout-secs` | `CONTROL_TOWER_TOKEN_IDLE_TIMEOUT_SECS` | `3600` (`0` disables)        |
| `--web-addr`                | `CONTROL_TOWER_WEB_ADDR`                | `127.0.0.1:8787`             |
| `--server-info`             | `CONTROL_TOWER_SERVER_INFO`             | `.control-tower/server.json` |
| `--plugin-dir`              | `CONTROL_TOWER_PLUGIN_DIR`               | unset (plugins disabled)     |

Run one control-tower process per project/store; the SQLite store takes an exclusive lock file and waiters live in memory, so a second process on the same `.roost/roost.sqlite3` fails with a store-in-use error.

Modes: default (`All`) serves stdio MCP + dashboard; `mcp` serves MCP only. In `All` mode, an explicitly configured plugin directory starts runtime plugins for dashboard tabs. `mcp` mode does not launch plugins. `web` (viewer-only) and `status` modes from the design are deferred — read `.control-tower/server.json` for the URL.

The dashboard/notify API is unauthenticated and binds `127.0.0.1` by default. A non-loopback `--web-addr` is refused unless `--allow-remote-web` (`CONTROL_TOWER_ALLOW_REMOTE_WEB`) is passed. Build the dashboard UI with `pnpm --dir ui build`; without `ui/dist` the server shows a fallback page.
