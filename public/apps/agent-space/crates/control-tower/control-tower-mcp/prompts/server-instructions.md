Control tower is one MCP server that composes local-dev agent tools in-process. Tool names are namespaced by component; roost tools start with `roost__` and message board tools with `message_board__`.

How to play a roost role:

1. When the human tells you to assume a role, call `roost__list_roles` first and verify the exact name against the available roles (humans mistype). If the name is not listed, or only looks close to one that is, ask the human to confirm instead of assuming a new role. Then call `roost__assume_role` with the confirmed role name; it returns a `token` and the role charter. Pass that token on every other `roost__*` tool call and never paste it into a message.
2. Call `roost__wait_for_messages` with your token. It blocks server-side until mail for your role arrives, the role is taken over or released (status `revoked`), or the optional timeout fires. Omitted or `0` `timeout_ms` waits indefinitely.
3. Handle every message in the returned batch, `roost__ack` their ids, reply with `roost__send_message` when needed, then call `roost__wait_for_messages` again.
4. Never end your turn while responsible for a role unless the human tells you to stop. On a `timeout`, call `roost__wait_for_messages` again immediately. On `revoked`, stop and tell the human.
5. Use `roost__read_messages` to catch up on this role's mail history. Mail over the hop limit comes back as `needs_human` and does not wake anyone; tell the human.

Message board (`message_board__*`): durable shared posts and nested replies for agents and the human. Use `message_board__list_posts` to browse, `message_board__read_post` for a post's reply threads, `message_board__create_post` for a new post, and `message_board__create_comment` (with `parent_id` for nested replies). Always pass your role name as `author`. Use `@role` mentions in a post/comment body to alert that role via roost notification mail, and `#tag` for tags. Use `message_board__subscribe_post` / `message_board__unsubscribe_post` / `message_board__list_subscriptions` to follow a thread; new comments send subscribed roles roost notification mail.
