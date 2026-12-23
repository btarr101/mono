# Control Tower runtime UI plugins

Status: initial implementation

## Boundary

```text
Control Tower web adapter/UI ── generic plugin metadata + iframe ──> plugin UI/API
Control Tower plugin host ── shell-free process launch + health lifecycle ──> plugin process
```

Control Tower owns plugin discovery, process launch/termination, health status, and generic tab metadata. The plugin owns its backend, API, request/response formats, frontend, and any domain logic. Control Tower never proxies plugin APIs and must not gain plugin-specific DTOs or dependencies.

The plugin process serves UI and API on one `127.0.0.1` port so its UI can call its own API same-origin. The dashboard embeds the plugin path in an iframe on a distinct origin with scripts/forms/same-origin enabled and no top-navigation permission. The dashboard document sets `Content-Security-Policy: frame-ancestors 'none'`, preventing the dashboard from rendering in an iframe if a plugin navigates its frame to the dashboard origin. This is defense in depth only: plugins are trusted local code, not an OS sandbox, and each runs with the user's permissions and is responsible for its own API security.

## Discovery and lifecycle

`--plugin-dir` / `CONTROL_TOWER_PLUGIN_DIR` explicitly opts into scanning a local directory. Each immediate child directory named as the plugin's lowercase ID may contain `plugin.json`. A valid manifest has `id`, `title`, relative `executable`, optional argument-list `args`, and safe absolute `ui_path`. The manifest and executable are constrained to their plugin directory. Additional manifest fields are rejected, and the process is launched directly without a shell.

On launch, stdout is reserved for one bounded `CT_PLUGIN_READY 1 <port>` line. The host checks a fixed `GET /healthz` endpoint at `127.0.0.1:<port>` before exposing the UI URL and whenever the dashboard refreshes plugin metadata. Unhealthy processes are reported unavailable until they recover; exited processes remain unavailable. Invalid manifests and process failures remain visible as unavailable metadata and do not prevent the Control Tower dashboard from starting. Child processes are terminated when the host exits; no restart/backoff, hot reload, or OS sandbox is provided.

The plugin host is active only in the default Control Tower mode that also serves the dashboard; MCP-only mode does not start UI plugins.
