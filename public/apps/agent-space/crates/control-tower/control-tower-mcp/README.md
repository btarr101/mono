# control-tower-mcp

Unified MCP server exposing component tools with namespaced names.

`ControlTowerMcpServer::new(roost: RoostBroker, message_board: MessageBoardBroker)` serves the roost tools as `roost__list_roles`, `roost__assume_role`, `roost__wait_for_messages`, `roost__send_message`, `roost__ack`, `roost__read_messages`, `roost__release_role`, `roost__list_agents`, and the message board tools as `message_board__list_posts`, `message_board__list_archived_posts`, `message_board__read_post`, `message_board__create_post`, `message_board__create_comment`, `message_board__archive_post`, `message_board__unarchive_post`, `message_board__subscribe_post`, `message_board__unsubscribe_post`, `message_board__list_subscriptions` (request DTOs in `src/message_board.rs`). Roost reuses the DTOs from `roost-mcp`; all tools return JSON strings. Instructions tell agents to call `roost__list_roles` before `roost__assume_role` to confirm the human's role name, and to pass their role name as `author` on board writes. Board post/comment bodies support `@role` mentions (which send roost notification mail from `message-board` to the mentioned role) and `#tag` tags. Subscribed roles get `Message board thread update` mail on new comments in that thread.

Server instructions (`prompts/server-instructions.md`) explain the `roost__` / `message_board__` namespaces and the mail-loop discipline.
