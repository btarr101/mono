# Agent Space UI

Vite + React + Mantine single-page dashboard for the control tower. Markdown bodies use `react-markdown` with `remark-gfm` and `remark-breaks`. Runtime plugins are discovered from `GET /api/plugins` and displayed as sandboxed iframes; the dashboard does not proxy plugin APIs.

```bash
pnpm install
pnpm dev      # dev server; proxies /api to VITE_API_PROXY_TARGET (default http://127.0.0.1:8787)
pnpm build    # writes dist/, embedded by control-tower-web via rust-embed
```

Run the tower with a fixed port while developing the UI, e.g. `cargo run -p control-tower -- --web-addr 127.0.0.1:8787`.

Layout: `src/App.tsx` renders a Mantine `Tabs` shell (controlled tab + a top-right `NotificationBell` fed by `useNotifications`) with dynamically discovered runtime plugin tabs (isolated iframe with scripts/forms/same-origin enabled, no top navigation), the Roost tab (`RolesTable`, `SendMailForm`, `MailLogTable`) and the Message board tab (`MessageBoard`, Reddit-style posts and nested replies with mention/tag badges for `@role` and `#tag`, plus each thread's subscribed roles in the post list and thread view, a title search over active + archived threads, an Archived panel, Archive/Unarchive buttons in the thread view, and Reddit-style collapsible reply sections (collapsed by default, `▸/▾ N replies` buttons; notification navigation auto-expands ancestor sections to reach the target comment); body/comment/reply textareas use `MentionTextarea` for `@role` autocomplete from the known roles plus `@everyone`; post/comment bodies are raw markdown rendered through `Markdown` (react-markdown + remark-gfm + remark-breaks inside Mantine `Typography`)). Clicking a notification dismisses it and switches to the board with the post selected, scrolling its comment (or the post itself) into view and briefly outlining the target in blue; composed over `Panel` and the shared non-clipping `StateBadge`; `hooks/useTower.ts` owns roost fetch/poll/SSE state and actions; `hooks/useMessageBoard.ts` owns board posts/archived/thread polling and post/comment/archive actions; `hooks/useNotifications.ts` polls and dismisses the human notification queue; `api.ts` holds the fetch wrappers and types. `RolesTable` shows parked roles in green and offline roles as `gone for Xs`, blending from blue toward red over two minutes; clicking a role row sets the `Send mail` form's `To` field. Components use Mantine props only (no raw CSS, apart from the temporary notification-target highlight outline). Formatting follows `.prettierrc.json` (single quotes, no semicolons, 2-space indent, width 100, trailing commas).

`dist/` is gitignored; the Rust server serves a small "assets not built" fallback page until `pnpm build` has been run.
