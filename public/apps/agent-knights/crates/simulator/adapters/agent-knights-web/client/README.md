# agent-knights-web client

React + TypeScript + Vite + Mantine frontend for the Agent Knights spectator/admin UI, matching the stack used by `the_peoples_edh_bracket` client.

The current app is a scaffold: Mantine provider/theme, React Router routes (`/`, `/games/:gameId`, `/create`, `/admin/login`), TanStack Query, and a `ky` API client are wired up so the full table UI can land on top of the `agent-knights-web` API.

## Development

```bash
pnpm install
pnpm dev
```

Vite proxies `/api` to the simulator web adapter at `http://127.0.0.1:8787` by default. Run the backend with:

```bash
cargo run -p agent-knights-simulator-cli -- web
```

## Build

```bash
pnpm build
```

`pnpm build` writes `dist/`, which the Rust crate embeds at compile time with `rust_embed` and serves with SPA fallback. Rebuild the Rust binary after rebuilding the client:

```bash
cargo build -p agent-knights-simulator-cli
```
