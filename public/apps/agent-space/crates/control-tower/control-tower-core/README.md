# control-tower-core

Shared configuration for the control tower.

`ControlTowerConfig` holds the roost state path, roles directory, max hops, dashboard bind address, and `.control-tower/server.json` path, with defaults matching the standalone roost layout. Re-exports `DEFAULT_ROOST_MAX_HOPS` from `roost-core`.
