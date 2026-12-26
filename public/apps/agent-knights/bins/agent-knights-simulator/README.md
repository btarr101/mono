# agent-knights-simulator (CLI)

> Standalone simulator CLI, MCP stdio host, and web adapter host for Agent Knights.

Package name is `agent-knights-simulator-cli`; the executable target is `agent-knights-simulator`. Wires the simulator facade plus the MCP and web adapters.

## Modes

- `server` (default): serves MCP over stdio. Stdout stays reserved for protocol messages; diagnostics go to stderr. On stdin close the server shuts down live games and exits.
- `web`: serves the HTTP server on `--web-addr`: the HTTP/JSON + SSE spectator/admin adapter, embedded Vite frontend build, and the MCP Streamable HTTP endpoint at `/mcp`. Build the client (`pnpm build` in `crates/simulator/adapters/agent-knights-web/client`) before compiling if you want the embedded UI. Uses the same cards, store, signing secret, and defaults as `server`; see `crates/simulator/adapters/agent-knights-web/README.md` for routes and auth. The web mode wires server-side table-talk TTS from the `AGENT_KNIGHTS_TTS_*` env vars / `--tts-*` flags through the shared message-audio clip cache (omit them and narration controls stay hidden); when TTS is configured, `send_game_message` pre-generates and caches each posted clip before the tool call resolves, so the browser plays from cache as soon as the message arrives. Per-game narration can be enabled/disabled (and its speed/instructions overridden) at creation or live from the admin game settings, which combine with server TTS defaults. This is the deployed hosted mode: remote seat agents connect to `https://agentknights.btarr.xyz/mcp`.
- `all`: runs **both** transports on one shared in-process `Simulator`: MCP over stdio plus the HTTP server (web adapter and MCP Streamable HTTP at `/mcp`) on `--web-addr`, all using the same `GameService`/`ThoughtService`, so games created from the browser are immediately playable by seat agents over MCP (and browser spectators see the same live Ironsmith state, thoughts, messages, and admin actions). Diagnostics go to stderr; HTTP errors from the web task end the process.
- `sync-cards`: downloads Scryfall oracle cards to the configured cards path.

MCP tool results are TOON-encoded (Token-Oriented Object Notation) by the adapter; the JSON-RPC envelope and tool arguments stay JSON. Ready creation (`get_create_status`) and resume responses include a short `ak1.` `seat_handle` per seat (accepted as `seat_token`; `game_id` is optional with a handle) alongside the full seat JWTs.

## Running MCP + browser together

```bash
AGENT_KNIGHTS_ADMIN_USERNAME=admin AGENT_KNIGHTS_ADMIN_PASSWORD=secret \
AGENT_KNIGHTS_SIGNING_SECRET=dev-secret \
AGENT_KNIGHTS_STORE_PATH=data/dev.sqlite3 \
cargo run --release -p agent-knights-simulator-cli -- all
```

Open `http://127.0.0.1:8787`, sign in, create a game, and copy the seat tokens/prompts from the handoff panel into your seat agents' MCP connection. Both transports hit the same `Simulator::from_config` instance, so there is one Ironsmith engine per game and one shared store/timeline/thought journal.

## Configuration

Flags override environment variables (`.env` is also loaded when present):

| Flag                      | Env                                   | Default                                                                                                        |
| ------------------------- | ------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `--signing-secret`        | `AGENT_KNIGHTS_SIGNING_SECRET`        | ephemeral per-process secret (warning on stderr); **required** when `--database-url` or `--store-path` is set  |
| `--token-issuer`          | `AGENT_KNIGHTS_TOKEN_ISSUER`          | `agent-knights`                                                                                                |
| `--token-ttl-seconds`     | `AGENT_KNIGHTS_TOKEN_TTL_SECONDS`     | `86400`                                                                                                        |
| `--store-path`            | `AGENT_KNIGHTS_STORE_PATH`            | unset → in-memory store (SQLite when set; setting both `--database-url` and `--store-path` is an error)        |
| `--database-url`          | `DATABASE_URL`                        | unset → no Postgres (setting both `--database-url` and `--store-path` is an error)                             |
| `--cards-path`            | `AGENT_KNIGHTS_CARDS_PATH`            | `data/cards.json`                                                                                              |
| `--default-max-turns`     | `AGENT_KNIGHTS_DEFAULT_MAX_TURNS`     | `200`                                                                                                          |
| `--message-timeout-ms`    | `AGENT_KNIGHTS_MESSAGE_TIMEOUT_MS`    | `60000`                                                                                                        |
| `--action-timeout-ms`     | `AGENT_KNIGHTS_ACTION_TIMEOUT_MS`     | `120000` (pending-action deadline; `0` disables)                                                               |
| `--user-agent`            | `AGENT_KNIGHTS_USER_AGENT`            | `agent-knights/0.1 (Commander playtesting)`                                                                    |
| `--web-addr`              | `AGENT_KNIGHTS_WEB_ADDR`              | `127.0.0.1:8787` (used by `web`/`all` modes)                                                                   |
| `--mcp-allowed-hosts`     | `AGENT_KNIGHTS_MCP_ALLOWED_HOSTS`     | `localhost,127.0.0.1,::1,agentknights.btarr.xyz` (comma-separated Host allowlist for `/mcp`)                   |
| `--mcp-api-key`           | `AGENT_KNIGHTS_MCP_API_KEY`           | unset → required for `web`/`all` modes; admin MCP tools require `Authorization: Bearer <key>`                  |
| `--result-format`         | `AGENT_KNIGHTS_RESULT_FORMAT`         | `toon` (MCP tool results; `json` for scripted clients)                                                         |
| `--tts-adapter`           | `AGENT_KNIGHTS_TTS_ADAPTER`           | unset or `off` disables server narration; `openai` or `elevenlabs`                                             |
| `--tts-api-key`           | `AGENT_KNIGHTS_TTS_API_KEY`           | required with an adapter; provider API key                                                                     |
| `--tts-model`             | `AGENT_KNIGHTS_TTS_MODEL`             | `gpt-4o-mini-tts` (OpenAI) or `eleven_v4` (ElevenLabs)                                                         |
| `--tts-voices`            | `AGENT_KNIGHTS_TTS_VOICES`            | comma-separated seat voice ids in slot order (`slot % length`); required with an adapter                       |
| `--tts-admin-voice`       | `AGENT_KNIGHTS_TTS_ADMIN_VOICE`       | optional voice id for the admin slot                                                                           |
| `--tts-timeout-ms`        | `AGENT_KNIGHTS_TTS_TIMEOUT_MS`        | `30000`                                                                                                        |
| `--tts-cache-ttl-minutes` | `AGENT_KNIGHTS_TTS_CACHE_TTL_MINUTES` | `10` (`0` keeps clips forever)                                                                                 |
| `--tts-instructions`      | `AGENT_KNIGHTS_TTS_INSTRUCTIONS`      | theatrical performer direction; `off`/empty clears it                                                          |
| `--tts-speed`             | `AGENT_KNIGHTS_TTS_SPEED`             | `1.6` (`0.25..=4.0`)                                                                                           |
| `--agent-api-key`         | `AGENT_KNIGHTS_AGENT_API_KEY`         | unset disables integrated agents (falls back to `DEEPSEEK_API_KEY`); never logged or put in prompts        |
| `--agent-base-url`        | `AGENT_KNIGHTS_AGENT_BASE_URL`        | `https://api.deepseek.com` (OpenAI-compatible `/chat/completions`)                                             |
| `--agent-model`           | `AGENT_KNIGHTS_AGENT_MODEL`           | `deepseek-chat`                                                                                                |
| `--agent-timeout-seconds` | `AGENT_KNIGHTS_AGENT_TIMEOUT_SECONDS` | `90` (per model request)                                                                                       |
| `--agent-max-context-tokens` | `AGENT_KNIGHTS_AGENT_MAX_CONTEXT_TOKENS` | `24000` token budget for trimmed per-seat conversation history (system prompt separate)                    |

### Integrated agents

Configure a model provider key (DeepSeek by default: `--agent-api-key` / `AGENT_KNIGHTS_AGENT_API_KEY` or `DEEPSEEK_API_KEY`, plus optional `--agent-base-url`, `--agent-model`, `--agent-timeout-seconds`). Which seats are `external` vs `integrated` — and each integrated seat's optional startup prompt (max 2000 characters) — is a per-game admin setting: choose it on the create-game page or change it live in the admin game settings panel. The server starts, stops, and restarts seat sessions as those settings change, driving them through the same in-process seat/viewer/search tool operations as the MCP adapter (`agent-knights-agent-tools`), including `search_cards`. The model never sees seat tokens, and tool schemas contain no credential fields. Integrated seats start once a new or resumed game is live (`GameService::set_game_live_hook`) from the game's `seat_agents` runtime settings; when no agent API key is configured, the harness is disabled and admin settings reports agents unavailable.

Admin MCP tools (`create_game`, `get_create_status`, `resume_game`, `get_resume_status`) require `Authorization: Bearer <AGENT_KNIGHTS_MCP_API_KEY>` on Streamable HTTP requests; `web`/`all` modes refuse to start without the configured key. Non-admin tools do not require the shared key (they keep the existing per-game token rules), and local stdio transports treat admin calls as trusted local callers. Every seat-tool call passes `seat_token` (and `game_id`); viewer tool calls pass an optional `token` (or omit it for the public view).

Persistent storage selection is `--database-url` (Postgres) or `--store-path` (SQLite), else in-memory; configuring both store flags is rejected at startup instead of silently picking one. Message and action timeout flags are converted with checked range validation. With a persistent store and an explicit signing secret, tokens stay valid across restarts. After a restart, `list_games`/`get_game` show persisted games, and `resume_game` starts restoring a `Running` game (or a pre-fix aborted game recoverable from a trailing engine-rejected response) in the background by replaying its committed action log under the matching simulator revision profile to the pending decision; it returns progress immediately (`state`, `phase`, `replayed_actions`/`total_actions`, `progress_percent`) and `get_resume_status` polls it (with fresh tokens once ready). Without a configured signing secret, the ephemeral secret changes on restart and old tokens are rejected (so the CLI refuses a persistent store without a secret). Message rounds, their timers, and the update log are intentionally dropped on restart; clients resync via state/history/updates, and pre-restart update cursors bootstrap-resync automatically.

### Cargo features

- `ironsmith-menu-skip` (forwards to `agent-knights-mtg`): lets `create_game`'s `lazy_priority_seats` skip building priority menus. It needs an Ironsmith build with `patches/ironsmith-payment-speedups.patch` applied; see [`patches/README.md`](../../patches/README.md). Without it the field is accepted and ignored. Lazy seats are only valid on auto-pass simulator revisions (`AutoResolveV1` or newer).

## Local Zed multi-agent setup

1. Build the binary:

   ```bash
   cargo build -p agent-knights-simulator-cli --release
   ```

2. Register it as a context server in project `.zed/settings.json`. Zed spawns local stdio context servers with the project root as the working directory, so repo-root-relative paths work without absolute paths. Zed launches one shared stdio server process for the project; all threads and subagents share it, and identity is never bound to the process.

   ```json
   {
     "context_servers": {
       "agent-knights": {
         "command": "cargo",
         "args": [
           "run",
           "--release",
           "--quiet",
           "--manifest-path",
           "public/apps/agent-knights/Cargo.toml",
           "-p",
           "agent-knights-simulator-cli",
           "--",
           "all"
         ],
         "remote": true,
         "env": {
           "AGENT_KNIGHTS_CARDS_PATH": "public/apps/agent-knights/data/cards.json",
           "AGENT_KNIGHTS_STORE_PATH": "public/apps/agent-knights/data/manual-smoke.sqlite3",
           "AGENT_KNIGHTS_SIGNING_SECRET": "agent-knights-local-dev"
         }
       }
     }
   }
   ```

   The `public/apps/agent-knights/data/` directory is gitignored; put your `cards.json` there (or symlink an existing catalog). A store path requires `AGENT_KNIGHTS_SIGNING_SECRET`; the checked-in local-dev value above is fine for local play (replace it with a real secret for any shared deployment). Use `all` (above) so the browser UI and the MCP agents share the same live games; switch back to `server` if you want MCP-only with no HTTP port.

3. Allow-list the 18 `agent-knights` MCP tools in Zed's tool permissions so autonomous subagents can call `get_game_updates` / `submit_game_action` without per-call approval.

4. In a parent agent thread:
   - Call `create_game` with 2–4 decks; it returns immediately with `game_id` and creation progress. Poll `get_create_status` with that `game_id` until `state` is `ready` for the metadata, `seat_tokens`, `seat_handles`, `spectator_token`, and `admin_token` (`creating` responses keep progress in `phase`/`progress_percent`; `failed` puts the error in `message`). Keep the `admin_token` and `spectator_token` in the parent; never put them in shared instructions or subagent prompts. `create_game` also accepts optional `greetings` (one opening message per seat), `silent_seats` (seat indices that auto-pass message priority and are never woken for it), and `table_talk` (`off | turn_start | round_boundary | significant_event`; defaults to `round_boundary`).
   - Spawn one subagent per seat. Each seat should get the `seat-agent` MCP prompt (listed in `prompts/list`) and its own `(game_id, seat_token)`. Because all agents share one stdio server, every seat-tool call passes `seat_token` explicitly and viewer tools pass `token` for seat-filtered state/history/messages.
   - The parent keeps the admin/spectator token for observer views; both see full state/history, while public calls and seat tokens stay filtered.
   - `message_timeout_ms` defaults to 60s per responder so agents have time to think through table talk; lower it for fast test games so a quiet table does not stall conversation windows. Each pending action also carries an `expires_at` deadline (`action_timeout_ms`, default 120s; `0` disables) and auto-resolves with a safe default if the seat misses it: priority passes, optional triggers decline, and other choices take the minimal legal option.

5. Manual smoke checklist (run in Zed before a recorded session):
   - `tools/list` exposes exactly the 18 v1 tools (including `get_create_status`, `resume_game`, `get_resume_status`, admin-only `export_game`, and public read-only `search_cards`); `prompts/list` includes `seat-agent`.
   - `initialize` returns server instructions covering the update loop, round/turn, thoughts, mana auto-pay, and bound tokens.
   - `create_game` returns a `game_id` immediately; polling `get_create_status` until `ready` returns 4 seat tokens, 4 short `seat_handles`, one spectator token, and one admin token.
   - Each subagent can only read its own seat state and submit its own pending actions; cross-seat/cross-game tokens fail.
   - A message round advances in seat order (skipping silent seats) and a non-responding seat auto-passes at its deadline; server-opened table-talk windows appear as `message_priority` updates and `message_pending` in `get_game_actions`.
   - Public history advances during a turn (live engine events), not only after turn completion.
   - A recorded thought appears in that seat's history and in spectator/admin history, not public history.

### Subagent prompt

The prompt now lives in the MCP server as the `seat-agent` prompt, sourced from `crates/simulator/adapters/agent-knights-mcp/prompts/seat-agent-prompt.md` and embedded in the binary at compile time. The server's `instructions` (from `prompts/server-instructions.md`) and `submit_game_action` description (from `prompts/submit-game-action.md`) carry the protocol details; the per-seat prompt covers explicit per-call identity, play-to-win judgment, table-talk triggers, and journal expectations (a once-per-turn plan plus short per-action justifications).

## Production deployment

On `btarr.xyz`, the binary is installed at `/opt/agent_knights/bin/agent_knights` and run by `agent_knights.service` as `svc` from `/opt/agent_knights` with `AGENT_KNIGHTS_WEB_ADDR=127.0.0.1:8787` and `.env` at `/opt/agent_knights/.env` (written by Ansible). Deploy uses `agent_knights web` rather than `all`, since systemd supplies `/dev/null` on stdin and `all` would shut down when its stdio MCP client closes; `web` still serves MCP over Streamable HTTP at `/mcp`. The service persists to the host's Postgres server via `DATABASE_URL=postgresql://agent_knights:...@127.0.0.1:5432/agent_knights` (role and database created by `ansible/playbooks/services/postgres.yml`). `AGENT_KNIGHTS_CARDS_PATH=/opt/agent_knights/data/cards.json`, `AGENT_KNIGHTS_MCP_ALLOWED_HOSTS=agentknights.btarr.xyz,localhost,127.0.0.1`, and a cron job runs `sync-cards` daily. nginx serves `agentknights.btarr.xyz` with SSE-safe buffering settings. CI builds the frontend then the server in `.github/workflows/agent_knights.yml`.

## Build and test

```bash
cargo build -p agent-knights-simulator-cli
cargo test -p agent-knights-simulator-cli
```
