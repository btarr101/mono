# agent-knights-mcp

> MCP adapter for Agent Knights (stdio and Streamable HTTP).

Thin translation layer: owns MCP tool DTOs/schemas, parses JSON tool arguments into core types, maps tokens to game/viewer/seat and thought journal handles, and applies adapter-level wait deadlines around the core update stream. Tool results are encoded as TOON (Token-Oriented Object Notation) via `toon-format` to reduce token usage; the MCP JSON-RPC envelope and tool arguments remain JSON.

Identity is explicit per call: seat tools require `seat_token` (a full seat JWT or its short `ak1.` seat handle; `game_id` may be inferred from either), viewer tools take an optional `token`, and no auth state is bound to the server process. Ready creation and resume snapshots return `seat_handles` per seat alongside `seat_tokens`; tokens are trimmed and may include a `Bearer ` prefix or surrounding quotes. The server exposes authoritative how-to-play `instructions`, a `seat-agent` example prompt, and payload-shape docs on `submit_game_action`, all embedded from the markdown files under `prompts/`.

## Transports

- **stdio** — `AgentKnightsMcpServer::serve(rmcp::transport::stdio())` for local clients such as Zed.
- **Streamable HTTP** — `AgentKnightsMcpServer::streamable_http(config)` returns an `rmcp` `StreamableHttpService`; the simulator CLI mounts it at `/mcp` in `web` and `all` modes on one shared `GameService`/`ThoughtService`. Behind nginx TLS it serves `https://agentknights.btarr.xyz/mcp`, so seat agents can run off-box. Host validation is configured via `StreamableHttpServerConfig::allowed_hosts` (`AGENT_KNIGHTS_MCP_ALLOWED_HOSTS`); tokens stay explicit per tool call, never bound to the transport/session.

## Boundaries

- Depends on `agent-knights-core`, `agent-knights-game`, and `agent-knights-thoughts`.
- Never depends on the concrete store or simulator facade; the CLI composes services and passes them in.
- Contains no game rules or transport-neutral domain logic.

## Tools (v1)

`create_game`, `get_create_status`, `list_games`, `get_game`, `resume_game`, `get_resume_status`, `get_game_state`, `get_game_history`, `get_game_messages`, `get_game_actions`, `record_thought`, `get_thoughts`, `send_game_message`, `pass_game_message_priority`, `get_game_updates`, `submit_game_action`, `export_game`.

- Pending actions include `expires_at` (from `create_game` `action_timeout_ms`, default 120000; `0` disables). When the deadline passes, the server auto-submits the pending action's deterministic safe default (priority pass, decline optional trigger, minimal legal choice) through the normal action path, and `next_step` tells the agent to answer before `expires_at`. `message_timeout_ms` defaults to 60000 per responder. Both deadlines are explained in the embedded `seat-agent` and server instructions.

- `create_game` starts deck resolution, catalog loading, deck validation, and engine startup in a background job (`state`: `creating | ready | failed`; `phase`: `resolving_decks | loading_cards | validating_decks | starting_engine | ready | failed`; `progress_percent`; `message`). It returns immediately with the assigned `game_id` plus progress; poll `get_create_status` with that `game_id` until `state` is `ready` for the metadata and `seat_tokens`/`seat_handles`/`spectator_token`/`admin_token` (a failed job keeps its error message in `message`). `get_create_status` is idempotent and also reports ready for an already-live game.
- `resume_game` takes `game_id` and starts restoring a persisted `Running` game from its setup and action log in the background, returning immediately with a progress snapshot (`state`: `resuming | ready | failed`; `phase`: `preparing_setup | loading_action_log | replaying | ready | failed`; `replayed_actions` / `total_actions` / `progress_percent`; `message`; plus `metadata`/`seat_tokens`/`seat_handles`/`spectator_token`/`admin_token` once `ready`). Calling it again returns the same job; `get_resume_status` polls progress without starting one. `list_games` and `get_game` read persisted metadata even before a game is resumed; other tools require a live (created or resumed) game.
- `get_game` includes sanitized creation `setup` (table-talk mode, timeouts, silent seats, names, seed, revision, and URL-only deck sources). `export_game` requires admin auth and returns metadata, sanitized setup, and the committed action log with tagged payloads for archival, including finished games; it never returns tokens.

- `get_game_updates` bounds `subscribe_updates` with `timeout_ms`, returns an empty batch with the cursor unchanged on timeout, and includes terminal `status`/`outcome`/`error`. Pending-action and message-priority batches include a `seat_state` snapshot; every pending action carries `significant`, `submission_template`, and `next_step` hints. `message_priority` events carry `next_step` and a `submission_template` for `send_game_message` / `pass_game_message_priority`.
- `get_game_actions` returns `message_pending` when this seat holds an active message window and has no pending game action.
- `submit_game_action` accepts priority shorthand `{ "action_index": n }` or tagged payloads (`boolean`, `number`, `text`, `objects`, `options`, `order`, `targets`, `attackers`, `blockers`, `distribution`, `colors`, `counters`, `partition`, `proliferate`, `mana_payment` including `auto`, and `pass_until` with `until`: `phase_end | turn_end | next_stack_change`). Payloads are parsed against the pending action's offered choices first into an `AcceptedGameAction`; invalid plays return a tool error without journaling the thought or ending the game (the same pending action stays active for retry). Rules-engine rejections (e.g. an illegal attacker declaration that core preview couldn't catch) return a tool error with the typed rejection reason plus the unchanged pending action's TOON-encoded retry choices, and the thought is only journaled after the engine accepts the action. Significant submissions require a `thought`; `mana_payment`, `pass_priority`, `pass_until`, and mechanical cost steps (hybrid/Phyrexian pip options whose prompt starts "Choose how to pay pip") are not significant and supplied thoughts are ignored. Table talk is posted only through `send_game_message` (there is no `message` field on `submit_game_action`).
- `create_game` accepts `table_talk` (`off | turn_start | round_boundary | significant_event`; defaults to `round_boundary`) to control server-opened message windows, alongside `greetings` and `silent_seats`; the snapshot carries the assigned `game_id` immediately and tokens once `get_create_status` reports `ready`.
- `create_game` accepts optional `lazy_priority_seats`: seat indices whose client passes priority except in its own main phase with an empty stack or when another player controls the top of the stack. Builds with the `ironsmith-menu-skip` feature pass for those seats without computing their menus in windows where that can't change later prompts; other builds accept the field and ask as usual. Lazy seats require an auto-pass simulator revision (`AutoResolveV1` or newer); out-of-range indices and setups or replayed action logs on `LegacyV1`/`SkipPolicyV1` fail creation.
- Tool results are TOON-encoded by default; `set_result_format(ResultFormat::Json)` (the CLI's `--result-format json`) switches every tool result to plain JSON for scripted clients.
- `record_thought`, `get_thoughts`, and `send_game_message` reject token-like or known-bound-token strings, including `ak1.` seat handles, so credentials cannot enter journals/messages/history.
- `mana_payment` is auto-paid by the engine when the plan is unambiguous; the prompt only appears for real choices. Current games use `SimulatorRevision::PacingV1` with Ironsmith's bounded priority menu and proven-only offers, so unaffordable phantom casts/activations are not offered (older revisions can still open a mana payment prompt with `payable: false`; the embedded instructions tell agents to submit `cancel` and pick another priority action). Priority windows with only pass and mana-ability options are auto-passed by the engine and do not emit pending actions; single-answer decisions (forced booleans, numbers, object/option selections, order, targets, distribution, counters, empty partitions/proliferations, empty attacker/blocker declarations, and forced color choices) are auto-submitted. `pass_until` stores a per-seat auto-pass window (`phase_end | turn_end | next_stack_change`) that expires on phase/turn/stack changes; under `QaFixesV1` and `PacingV1`, `next_stack_change` waits for a new stack object or turn end (existing trigger resolutions do not re-wake the seat), repeated identical optional triggers reuse the first answer, and non-active seats skip priority during an active-player multi-trigger batch. The skip policy also reuses identical empty-stack pass signatures across steps, only wakes non-active seats at declare-blockers and end-step windows, never prompts eliminated seats, filters stale object candidates, and records an auto-resolved blockers note in history. Table-talk windows pause pending action deadlines and emit refreshed `expires_at` values; eliminated seats are skipped in message rotation but may still post. History life events carry `amount` and resulting `life`, while damage events carry `amount`.
- Current turn state is reported as `round` + `turn` (Round N, Turn M = the Mth seat's turn in the Nth rotation), not a monotonic turn counter. State object DTOs include attachment relations (`attached_to` / `attachments`), concise `buffs` strings, and `command_tax` for command-zone commanders; stack entries include `ability_text` for abilities on the stack.
- Priority pending actions mention the `pass_until` payload in `next_step`; significant actions require a journal thought and no longer carry a `message` field in `submission_template`.
- `message_priority` updates and `message_pending` responses carry the round `trigger` and the last two `recent_messages`; `next_step` quotes the latest post so replies react to the actual table talk.
- Embedded `seat-agent` and server instructions frame table talk as a political win condition (point at the biggest threat, propose truces, threaten proportional retaliation, ask for answers, bluff, deny; 1–2 sentences ~15–25 words tied to the current board; don't repeat greetings or narrate land drops).

## Prompts and embedded docs

| File                             | Used as                                                                  |
| -------------------------------- | ------------------------------------------------------------------------ |
| `prompts/server-instructions.md` | Server `instructions` in `initialize`                                    |
| `prompts/seat-agent-prompt.md`   | MCP prompt `seat-agent` (arguments: seat, player_name, color, deck_name) |
| `prompts/submit-game-action.md`  | `submit_game_action` tool description                                    |

All three are embedded with `include_str!`, so the binary has no runtime file dependency.

## Modules

| Module           | Contents                                                                                                                                |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `server`         | `AgentKnightsMcpServer` with rmcp tool/prompt routers, `streamable_http` service factory, token resolution, redaction, and the 17 tools |
| `dto::requests`  | Request DTOs with `serde` + `JsonSchema` and action payload parsing                                                                     |
| `dto::responses` | Response DTOs and core-to-wire serialization                                                                                            |

## Testing

```bash
cargo test -p agent-knights-mcp
cargo fmt --all --check
```
