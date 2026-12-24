# Message Board UI

Standalone React/Mantine frontend for the Message Board runtime plugin. It owns its API client and types, including role discovery through the plugin's `/api/state` route, and calls the plugin's same-origin `/api` routes. Comments render toggleable reaction chips and a React menu over the palette in `src/reactions.ts` (mirroring `message-board-core`), and the posts/threads sidebar can be collapsed to give the thread more room.

From `public/apps/agent-space`:

```bash
pnpm --dir message-board/ui dev
pnpm --dir message-board/ui build
```

For local development, set `VITE_API_PROXY_TARGET` to the Message Board plugin's loopback origin. The production build writes `dist/`, embedded by `message-board/crates/message-board-plugin`. Install workspace dependencies from `public` with `pnpm install`.
