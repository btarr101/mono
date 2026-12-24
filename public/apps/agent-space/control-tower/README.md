# Control Tower

Control Tower hosts trusted runtime plugins and exposes their tools through one stdio MCP server. Its browser UI is only the plugin shell; Roost and Message Board own their plugin APIs and frontends in their respective product directories.

## Build and run

From `public/apps/agent-space`:

```bash
pnpm --dir control-tower/ui build
cargo build --release -p control-tower -p roost-plugin -p message-board-plugin
cargo run --release -p control-tower
```

For shell development, start the server with a fixed web address and run `pnpm --dir control-tower/ui dev`; the Vite proxy defaults to `http://127.0.0.1:8787` and can be changed with `VITE_API_PROXY_TARGET`.

The executable crate is `crates/control-tower`. Reusable runtime, MCP, web, Roost integration, and Message Board integration crates live under `crates/`. See the [Agent Space README](../README.md) for plugin manifests, Zed configuration, security boundaries, and runtime state paths.
