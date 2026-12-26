# agent-knights-wire

> Shared transport-neutral wire contracts for the Agent Knights web and MCP adapters.

Holds the response DTOs and core-to-wire mappings both adapters serialize, the agent-facing hint builders (`significant_hint`, `submission_template`, `next_step`, message-priority guidance), the shared create-game request/defaults builder (`CreateGameRequest::into_setup` builds per-seat core `SeatSetup` entries and returns a typed `CreateGameRequestError` for mismatched seat-field lengths, out-of-range silent seats, or out-of-range `tts_speed`), pagination and update-timeout policy, bearer parsing, constant-time byte comparison, and token-leak detection. `CreateGameRequest` accepts an optional `tts` setting (`NarrationSettingsDto`: `disabled` or `enabled` with optional `speed`/`instructions`) and optional `seat_agents` (one `{kind: external|integrated, startup_prompt?}` per seat; startup prompts are validated/trimmed against core `SEAT_STARTUP_PROMPT_MAX_CHARS`); `GameSetupSummaryDto` mirrors both. Adapters keep only transport-specific projections (web `live`/`seat_lives`, browser token omission via `CoreTokenExposure::Omit`, MCP core-token inclusion via `CoreTokenExposure::Include`, MCP tool request schemas/errors/TOON encoding). Flat metadata/update DTOs keep the existing `status`/`outcome`/`error` wire fields derived from core's closed `GameTerminal`. `MessagePageDto` carries `tts_enabled`; the web adapter sets it from server TTS availability and the game's own TTS setting, other adapters leave it false.other adapters leave it false. `UpdateBatchDto` serializes `cursor` as a **decimal string** (not a JSON number) so 64-bit resumed-game cursors survive clients that parse numbers as doubles; MCP's `get_game_updates` request accepts that string or a legacy bare integer. The `submission_template` for `GameActionChoices::Order` advertises `{"kind":"objects","object_ids":[...]}` (the payload the tools actually accept).

## Boundaries

- Depends on `agent-knights-core` and `agent-knights-game`, plus `serde`/`serde_json`/`schemars`/`chrono`.
- Never depends on `axum`, `rmcp`, `http`, `agent-knights-thoughts`, the store, or either adapter crate.
- Web and MCP both depend on this crate; neither depends on the other.

## Modules

| Module       | Contents                                                           |
| ------------ | ------------------------------------------------------------------ |
| `responses`  | Shared response DTOs/mappings, typed create/resume ready payloads  |
| `requests`   | Shared `CreateGameRequest`/`TableTalkModeRequest` and `into_setup` |
| `agent`      | Pending-action/message-priority hint and template derivation       |
| `limits`     | Shared pagination (`resolve_page_limit`) and update timeout clamp  |
| `http_auth`  | Case-insensitive `Bearer` parsing and constant-time comparison     |
| `token_leak` | Token/JWT/compact `ak1.`/`ak2.` seat-handle leak detection         |

## Testing

```bash
cargo test -p agent-knights-wire
```
