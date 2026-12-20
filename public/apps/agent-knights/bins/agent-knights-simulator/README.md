# agent-knights-simulator (CLI)

> Standalone simulator CLI and MCP stdio host for Agent Knights.

Package name is `agent-knights-simulator-cli`; the executable target is `agent-knights-simulator`. Wires the simulator facade and MCP adapter only.

## Modes

- `server` (default): serves MCP over stdio. Stdout stays reserved for protocol messages; diagnostics go to stderr. On stdin close the server shuts down live games and exits.
- `sync-cards`: downloads Scryfall oracle cards to the configured cards path.

## Configuration

Flags override environment variables (`.env` is also loaded when present):

| Flag                   | Env                                | Default                                          |
| ---------------------- | ---------------------------------- | ------------------------------------------------ |
| `--signing-secret`     | `AGENT_KNIGHTS_SIGNING_SECRET`     | ephemeral per-process secret (warning on stderr) |
| `--token-issuer`       | `AGENT_KNIGHTS_TOKEN_ISSUER`       | `agent-knights`                                  |
| `--token-ttl-seconds`  | `AGENT_KNIGHTS_TOKEN_TTL_SECONDS`  | `86400`                                          |
| `--store-path`         | `AGENT_KNIGHTS_STORE_PATH`         | unset → in-memory store                          |
| `--cards-path`         | `AGENT_KNIGHTS_CARDS_PATH`         | `data/cards.json`                                |
| `--default-max-turns`  | `AGENT_KNIGHTS_DEFAULT_MAX_TURNS`  | `200`                                            |
| `--message-timeout-ms` | `AGENT_KNIGHTS_MESSAGE_TIMEOUT_MS` | `30000`                                          |
| `--user-agent`         | `AGENT_KNIGHTS_USER_AGENT`         | `agent-knights/0.1 (Commander playtesting)`      |

## Build and test

```bash
cargo build -p agent-knights-simulator-cli
cargo test -p agent-knights-simulator-cli
```
