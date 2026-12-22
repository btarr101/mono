# control-tower-core

Shared configuration for the control tower.

`ControlTowerConfig` holds the roost state path, roles directory, message board state path (`.roost/message-board.sqlite3`), max hops, token idle timeout, dashboard bind address, and `.control-tower/server.json` path, with defaults matching the standalone roost layout. Re-exports `DEFAULT_ROOST_MAX_HOPS` and `DEFAULT_ROOST_TOKEN_IDLE_TIMEOUT_SECS` from `roost-core`.
