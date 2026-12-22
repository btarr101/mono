# control-tower-board

Glue crate that builds the message board component for the control tower.

`build_board_broker(&ControlTowerConfig) -> Result<BoardBroker, BoardComponentError>` creates the state directory and opens `BoardStore` at `board_state_path`. The control tower shares the returned broker between its MCP (`board__*` tools) and web handlers.
