Roost manages push-based agents. Each managed agent is one persistent native Zed thread, and each agent may carry one role (roles are one-to-one with agents).

How it works:

1. The human or another plugin creates managed agents with `create_agent` / `list_managed_agents` and sends work with `send_to_agent` (by agent id or role).
2. Roost stores each notification durably, coalesces queued notifications into a batch, and pushes it into the agent's Zed thread as a `[roost] ...` prompt.
3. When a `[roost] ...` prompt arrives, handle the notification with your tools, then end your turn. Idle is normal; Roost wakes you again when something needs attention. Do not poll, sleep, or wait for messages.
4. Use `read_notifications` for a non-blocking view of an agent's recent notifications and delivery batches.

Boards and plugins address managed agents by role (for example `@qa`) or by agent id; Roost resolves both to the agent's thread.
