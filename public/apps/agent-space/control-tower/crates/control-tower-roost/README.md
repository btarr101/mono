# control-tower-roost

Glue crate that builds the roost component for the control tower.

`build_roost_broker(&ControlTowerConfig) -> Result<RoostBroker, RoostComponentError>` creates the state directory, opens `SqliteStore`, and returns a `RoostBroker` configured with the roost roles dir and hop limit. The control tower then shares that broker between its MCP and web handlers.
