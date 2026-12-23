# control-tower-plugin

Generic Control Tower runtime plugin discovery and process lifecycle. Plugins are explicitly configured in one JSON manifest. The host starts each declared executable directly (never through a shell), waits for a bounded readiness handshake, probes its loopback health endpoint, and exposes only generic UI metadata to the dashboard.

A plugin is trusted local code, not sandboxed by the process manager. Its UI and API should share one loopback origin and are embedded in an iframe on a separate origin. The iframe allows scripts, forms, and same-origin behavior so the plugin UI can call its own API. Control Tower also sets `Content-Security-Policy: frame-ancestors 'none'` on its dashboard document, preventing the dashboard from rendering if a plugin navigates its frame to the Control Tower origin. This is defense in depth, not an OS sandbox or a boundary against arbitrary native plugin code. Only enable plugins you trust. Plugin requests, payloads, and API contracts remain owned by the plugin; Control Tower does not proxy them.

## Manifest

```json
{
  "plugins": [
    {
      "id": "example-tool",
      "title": "Example Tool",
      "executable": "target/debug/example-tool",
      "args": [],
      "ui_path": "/"
    }
  ]
}
```

Executable paths are resolved from Control Tower's working directory and must identify regular files; this allows entries to point directly to binaries under `target/`. The manifest is trusted local configuration, and enabling an executable runs it with the user's permissions. Additional manifest fields are rejected. `args` is an argument vector and is never interpreted by a shell. `ui_path` must be a safe absolute URL path (no query, fragment, percent escapes, or parent segments).

At startup the process binds an available port on `127.0.0.1`, serves both its UI and API from that origin, and writes exactly one readiness line to stdout:

```text
CT_PLUGIN_READY 1 <port>
```

The host checks `GET /healthz` on `127.0.0.1:<port>` before marking the plugin available and rechecks it whenever the dashboard refreshes plugin metadata. An unhealthy process is reported unavailable until its health check recovers; an exited process stays unavailable. Keep stdout reserved for readiness; write diagnostics to stderr. Plugins must not log submitted content. Failed or malformed plugins are shown as unavailable and do not prevent Control Tower from starting. Plugin processes inherit Control Tower's working directory; relative plugin data paths therefore resolve from the directory Control Tower was launched in.

`ControlTowerPluginHost::load_with_env` can add per-plugin environment overrides without teaching the generic host about a plugin's domain configuration. Tool calls use bounded loopback JSON requests to `/api/mcp/call` with 1 MiB request and response limits. Ordinary calls have a 10-second timeout; Roost's finite wait timeout includes a protocol margin, while omitted or zero wait timeouts remain indefinite.

See the parent Agent Space README for the `CONTROL_TOWER_PLUGIN_MANIFEST` setting and lifecycle limitations.
