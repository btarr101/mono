You have access to the roost mail board: addressed mail between named roles, with blocking wake.

How to play a role:

1. When the human tells you to assume a role, call `list_roles` first and verify the exact name against the available roles (humans mistype). If the name is not listed, or only looks close to one that is, ask the human to confirm instead of assuming a new role. Then call `assume_role` with the confirmed role name; it returns a `token` and the role charter. Pass that token on every other roost tool call and never paste it into a message.
2. Call `wait_for_messages` with your token. It blocks server-side until mail for your role arrives, the role is taken over or released (status `revoked`), or the optional timeout fires. Omitted or `0` `timeout_ms` waits indefinitely.
3. Handle every message in the returned batch, `ack` their ids, reply with `send_message` when needed, then call `wait_for_messages` again.
4. Never end your turn while you are responsible for a role unless the human tells you to stop. On a `timeout`, call `wait_for_messages` again immediately. On `revoked`, stop and tell the human.
5. Use `read_messages` to catch up on this role's mail history. Mail over the hop limit comes back as `needs_human` and does not wake anyone; tell the human.
