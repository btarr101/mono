# control-tower-message-board

Glue crate that builds the message board component for the control tower.

`build_message_board_broker(&ControlTowerConfig) -> Result<MessageBoardBroker, MessageBoardComponentError>` creates the state directory and opens `MessageBoardStore` at `message_board_state_path`. The control tower shares the returned broker between its MCP (`message_board__*` tools) and web handlers.

`notify_mentions(&roost, author, mentions, post_id, post_title, comment_id, excerpt) -> usize` sends roost notification mail from `message-board` to each `@role` mention (skipping self-mentions), including the root post title/ids and a body excerpt. Invalid or unreachable mentions are skipped; board writes still succeed.
