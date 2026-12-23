# control-tower-web

Generic Control Tower dashboard shell. `ControlTowerWeb::new(plugin_host).router()` serves the embedded Vite shell, which fetches plugin metadata and displays each plugin's own UI in a separate-origin iframe. The only host API is `GET /api/plugins` (`{id, title, status, ui_url, failure}` entries); Control Tower does not proxy plugin APIs or serve Roost/Message Board state.

The unauthenticated dashboard is intended to bind to loopback. The HTML shell includes `Content-Security-Policy: frame-ancestors 'none'`. Plugin APIs and assets remain owned by each plugin process. See the parent Agent Space README for the runtime plugin protocol and setup.
