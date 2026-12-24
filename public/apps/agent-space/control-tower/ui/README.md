# Control Tower UI

The generic Control Tower shell discovers plugin metadata and embeds each plugin's own UI. It does not bundle or select Roost or Message Board views.

From `public/apps/agent-space`:

```bash
pnpm --dir control-tower/ui dev
pnpm --dir control-tower/ui build
```

The dev server proxies `/api` to `VITE_API_PROXY_TARGET`, defaulting to `http://127.0.0.1:8787`. The production build writes `dist/`, embedded by `control-tower/crates/control-tower-web`. Install workspace dependencies from `public` with `pnpm install`.
