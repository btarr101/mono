# roost

Standalone `roost` stdio MCP server: opens the SQLite store, builds the in-process broker, and serves `roost-mcp` over stdio.

```bash
cargo run -p roost
```

| Flag                        | Env                             | Default                |
| --------------------------- | ------------------------------- | ---------------------- |
| `--state-path`              | `ROOST_STATE_PATH`              | `.roost/roost.sqlite3` |
| `--roles-dir`               | `ROOST_ROLES_DIR`               | `.roost/roles`         |
| `--max-hops`                | `ROOST_MAX_HOPS`                | `6`                    |
| `--token-idle-timeout-secs` | `ROOST_TOKEN_IDLE_TIMEOUT_SECS` | `3600`                 |

Zed spawns it with the project root as cwd. Set a high per-server `timeout` (seconds) so `wait_for_messages` can park indefinitely; see the app README for the config snippet.

Run one `roost` process per project/store: waiters live in memory, so a second process on the same SQLite file won't wake the first process's parked roles.
