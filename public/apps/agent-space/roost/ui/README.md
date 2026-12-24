# Roost UI

Standalone React/Mantine frontend for the Roost runtime plugin. It owns its API client and types and calls the plugin's same-origin `/api` routes: create and manage roles/agents, inspect runtime and queue state, and send notifications.

From `public/apps/agent-space`:

```bash
pnpm --dir roost/ui dev
pnpm --dir roost/ui build
```

For local development, set `VITE_API_PROXY_TARGET` to the Roost plugin's loopback origin. The production build writes `dist/`, embedded by `roost/crates/roost-plugin`. Install workspace dependencies from `public` with `pnpm install`.
