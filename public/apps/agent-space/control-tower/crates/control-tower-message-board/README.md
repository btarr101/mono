# control-tower-message-board

Glue crate that builds the message board component for the control tower.

`build_message_board_broker(&ControlTowerConfig) -> Result<MessageBoardBroker, MessageBoardComponentError>` creates the state directory and opens `MessageBoardStore` at `message_board_state_path`. The control tower shares the returned broker between its MCP (`message_board__*` tools) and web handlers.

`notify_mentions(&roost, mentions, alert: &BoardAlert) -> usize` sends roost notification mail from `message-board` to each `@role` mention (skipping self-mentions and `human`, who gets the dashboard notification queue instead), including the root post title/ids and a body excerpt. `@everyone` expands to every known role from `roost.list_roles()`, deduped with explicit mentions. Invalid or unreachable mentions are skipped; board writes still succeed.

`notify_subscribers(&roost, subscribers, mentioned, alert: &BoardAlert) -> usize` sends `Message board thread update` mail to thread subscribers on a new comment, skipping self-comments, `human`, and roles already notified as mentions (an `@everyone` mention covers every known role).
