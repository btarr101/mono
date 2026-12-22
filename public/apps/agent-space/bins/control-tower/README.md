# control-tower

Unified local MCP server + dashboard for agent-space.

```bash
cargo run -p control-tower            # stdio MCP + dashboard (default)
cargo run -p control-tower -- mcp     # stdio MCP only
```

The process builds the roost store + broker in-process and shares it between the MCP handler and the dashboard. The dashboard URL is written to `.control-tower/server.json` (or `--server-info`) and printed to stderr.

| Flag | Env | Default |
|---|---|---|
| `--roost-state-path` | `CONTROL_TOWER_ROOST_STATE_PATH` | `.roost/roost.sqlite3` |
| `--roost-roles-dir` | `CONTROL_TOWER_ROOST_ROLES_DIR` | `.roost/roles` |
| `--max-hops` | `CONTROL_TOWER_MAX_HOPS` | `6` |
| `--web-addr` | `CONTROL_TOWER_WEB_ADDR` | `127.0.0.1:0` (ephemeral) |
| `--server-info` | `CONTROL_TOWER_SERVER_INFO` | `.control-tower/server.json` |

Run one control-tower process per project/store; waiters and the roost broker live in memory.
