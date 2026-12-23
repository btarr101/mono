# control-tower-plugin

Generic Control Tower runtime plugin discovery and process lifecycle. Plugins are explicitly enabled by placing one directory per plugin under a configured plugin directory; each directory contains a `plugin.json` manifest and its executable. The host starts the executable directly (never through a shell), waits for a bounded readiness handshake, probes its loopback health endpoint, and exposes only generic UI metadata to the dashboard.

A plugin is trusted local code, not sandboxed by the process manager. Its UI and API should share one loopback origin and are embedded in an iframe on a separate origin. The iframe allows scripts, forms, and same-origin behavior so the plugin UI can call its own API. Control Tower also sets `Content-Security-Policy: frame-ancestors 'none'` on its dashboard document, preventing the dashboard from rendering if a plugin navigates its frame to the Control Tower origin. This is defense in depth, not an OS sandbox or a boundary against arbitrary native plugin code. Only enable plugins you trust. Plugin requests, payloads, and API contracts remain owned by the plugin; Control Tower does not proxy them.

## Manifest

```json
{
  "id": "example-tool",
  "title": "Example Tool",
  "executable": "bin/example-tool",
  "args": [],
  "ui_path": "/"
}
```

The executable path must resolve to a regular file inside that plugin directory. Additional manifest fields are rejected. `args` is an argument vector and is never interpreted by a shell. `ui_path` must be a safe absolute URL path (no query, fragment, percent escapes, or parent segments).

At startup the process binds an available port on `127.0.0.1`, serves both its UI and API from that origin, and writes exactly one readiness line to stdout:

```text
CT_PLUGIN_READY 1 <port>
```

The host checks `GET /healthz` on `127.0.0.1:<port>` before marking the plugin available and rechecks it whenever the dashboard refreshes plugin metadata. An unhealthy process is reported unavailable until its health check recovers; an exited process stays unavailable. Keep stdout reserved for readiness; write diagnostics to stderr. Plugins must not log submitted content. Failed or malformed plugins are shown as unavailable and do not prevent Control Tower from starting.

See the parent Agent Space README for the `CONTROL_TOWER_PLUGIN_DIR` setting and lifecycle limitations.
