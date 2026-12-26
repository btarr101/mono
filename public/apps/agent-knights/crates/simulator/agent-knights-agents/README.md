# agent-knights-agents

> Integrated seat agent harness and OpenAI-compatible / DeepSeek model provider for Agent Knights.

Lets the Agent Knights server play seats itself: per-seat sessions long-poll updates, prompt a tool-calling model, execute an allowlisted seat tool set in-process through `agent-knights-agent-tools`, and record thoughts/table talk through the normal journal/message paths. The model never sees seat tokens; exposed tool schemas contain no credential fields and the harness injects the server-held seat credential internally.

## Modules

| Module     | Contents                                                                                                                                                                                                                                                                                            |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------- | -------- | ------ | ------- | --------------------------------------------- |
| `provider` | `ChatModel` trait, `ChatMessage`/`ToolDefinition`/`ChatRequest`/`ChatResponse`, and `OpenAiCompatibleModel` (`OpenAiCompatibleConfig::deepseek` defaults to `https://api.deepseek.com` + `deepseek-chat`; key kept out of `Debug`/logs)                                                             |
| `tools`    | `IntegratedToolbox`: model-facing tool definitions (no credentials) and execution for `get_game_state`, `get_game_actions`, `get_game_history`, `get_game_messages`, `record_thought`, `get_thoughts`, `send_game_message`, `pass_game_message_priority`, `search_cards`, `submit_game_action`      |
| `session`  | `AgentSessionConfig`, `run_seat_agent`: update long-poll → event trigger → tool-calling loop → pending-action reminders; context trimming by token budget (`max_context_tokens`, default 24,000, ~4 chars/token heuristic, oldest user-turn boundary dropped first; configurable via `--agent-max-context-tokens` / `AGENT_KNIGHTS_AGENT_MAX_CONTEXT_TOKENS`), cancellation; `startup_prompt` appended after the base prompt (limit enforced by `SeatAgentSettings::normalized` / `SEAT_STARTUP_PROMPT_MAX_CHARS`)      |
| `harness`  | `HarnessManager` keyed by `(game_id, seat)`: `on_game_live` (registered as the `GameService` game-live hook; starts sessions from the game's `GameRuntimeSettings::seat_agents`), `sync_game_settings` (reconciles after admin settings updates), `start_seat`, `stop_seat`, `stop_all`, `statuses` |
| `status`   | `AgentRunStateKind` (`starting                                                                                                                                                                                                                                                                      | waiting | thinking | acting | stopped | error`), `AgentRunStatus`, and `StatusHandle` |

## Configuration

Model provider configuration is server-level (CLI `agent-knights-simulator`):

- `--agent-api-key` / `AGENT_KNIGHTS_AGENT_API_KEY` (fallback `DEEPSEEK_API_KEY`): provider API key; when unset the harness is disabled and admin settings reports agents unavailable. Never logged or placed in prompts/history.
- `--agent-base-url` / `AGENT_KNIGHTS_AGENT_BASE_URL` (default `https://api.deepseek.com`) and `--agent-model` / `AGENT_KNIGHTS_AGENT_MODEL` (default `deepseek-chat`): point at DeepSeek or any OpenAI-compatible chat-completions endpoint.
- `--agent-timeout-seconds` / `AGENT_KNIGHTS_AGENT_TIMEOUT_SECONDS` (default 90).

Seat selection and prompts are per game, not server-level:

- Each seat is `external` (default; played by connected clients/humans) or `integrated` (played by this harness), optionally with a startup prompt (max 2000 characters). These live in `SeatSetup::agent` / `GameRuntimeSettings::seat_agents`, are set on the create-game page or live in the admin game settings panel (`POST /api/games/{id}/admin/settings`, `seat_agents`), and persist with the game setup for resume/detail views.
- On a newly created or resumed live game, `HarnessManager::on_game_live` reads the runtime settings and starts integrated seats. Admin updates call the web adapter's agent-settings hook (`HarnessManager::sync_game_settings`), which starts newly integrated seats, stops seats switched to external, and restarts a seat whose startup prompt changed.
- Create-time request shape: `CreateGameRequest::seat_agents` (per-seat `{ "kind": "external" | "integrated", "startup_prompt"?: string }`), validated by core `SeatAgentSettings::normalized`.

## Boundaries

- Depends on `agent-knights-agent-tools`, `agent-knights-core`, and `agent-knights-game`; never on the web adapter, MCP crate, or concrete store.
- Admin settings endpoints/UI live in `agent-knights-web`; this crate only exposes the sync hook called by composition.

## Testing

```bash
cargo test -p agent-knights-agents
```

`tests/harness.rs` covers the DeepSeek/OpenAI-compatible request shape + auth header + tool-call parsing against a mock HTTP server, tool schemas containing no credentials, seat-settings prompt normalization/limits, and an end-to-end fake-engine game where a scripted model calls `get_game_actions` and commits `submit_game_action` through `HarnessManager`.
