# Control Tower runtime plugins

Status: initial implementation

## Boundary

```text
Control Tower web adapter/UI ── generic plugin metadata + iframe ──> plugin UI/API
Control Tower plugin host ── shell-free process launch + health lifecycle ──> plugin process
```

Control Tower owns plugin discovery, process launch/termination, health status, and generic tab metadata. The plugin owns its backend, API, request/response formats, frontend, and any domain logic. Control Tower never proxies plugin APIs and must not gain plugin-specific DTOs or dependencies.

The plugin process serves UI and API on one `127.0.0.1` port so its UI can call its own API same-origin. The dashboard embeds the plugin path in an iframe on a distinct origin with scripts/forms/same-origin enabled and no top-navigation permission. The dashboard document sets `Content-Security-Policy: frame-ancestors 'none'`, preventing the dashboard from rendering in an iframe if a plugin navigates its frame to the dashboard origin. This is defense in depth only: plugins are trusted local code, not an OS sandbox, and each runs with the user's permissions and is responsible for its own API security.

## Discovery and lifecycle

`--plugin-manifest` / `CONTROL_TOWER_PLUGIN_MANIFEST` selects one JSON file with a `plugins` array. Each entry declares `id`, `title`, `executable`, optional argument-list `args`, and safe absolute `ui_path`. Executable paths are resolved from the Control Tower working directory so they can reference binaries in `target/`. Additional fields are rejected, and each process is launched directly without a shell.

On launch, stdout is reserved for one bounded `CT_PLUGIN_READY 1 <port>` line. The host checks a fixed `GET /healthz` endpoint at `127.0.0.1:<port>` before exposing the UI URL and whenever the dashboard refreshes plugin metadata. Unhealthy processes are reported unavailable until they recover; exited processes remain unavailable. Invalid manifests and process failures remain visible as unavailable metadata and do not prevent the Control Tower dashboard from starting. Child processes are terminated when the host exits; no restart/backoff, hot reload, or OS sandbox is provided.

The plugin host starts configured processes in both dashboard and MCP-only modes. The dashboard serves only the generic shell and plugin metadata; plugin APIs and UI assets remain on their own loopback origins.
