# agent-knights-core

> Shared, transport-neutral domain contracts for Agent Knights.

This crate owns the types, auth rules, timeline contract, and storage traits shared by the simulator services and adapters. It is library-first and has no MCP, JSON-schema, wire DTO, or concrete store dependencies.

## Responsibilities

- Typed identifiers (`GameId`, `SeatId`, `GameActionId`, `MessageId`, `MessageRoundId`, `ThoughtId`, `UpdateCursor`, `TimelineSeq`, `GameObjectId`)
- `SeatScope`, typed `CoreError` / `PaginationError` errors (including `CoreError::ActionRejected(ActionRejection)` for engine-rejected submissions), pagination requests/helpers (every request constructor rejects `limit == 0` and `limit > MAX_PAGE_LIMIT` via `PaginationError`; `MessagePageRequest` supports forward `After { after, limit }` paging and `Latest { limit }` tail pages)
- Stateless HS256 JWT tokens: claims/signer/verifier and redacted typed token wrappers (`Token`, `SeatToken`, `SpectatorToken`, `AdminToken`), plus compact `SeatHandleToken` credentials (`ak2.<base32 game>.<seat>.<base36 exp>.<32-hex tag>`, 16-byte HMAC-SHA256 tag) accepted anywhere a seat token is; legacy `ak1` handles with their 4-byte tag still verify, and signing/encoding paths return typed `CoreError`s instead of panicking
- Public metadata and role-filtered state views (`Public` / `Seat` / `Full`), including `round` + `turn` (MTG rotation/position via `turn_position`). `SeatGameState.hand` and `FullPlayerHiddenState.hand`/`library` share immutable `Arc<[GameObjectView]>` slices so snapshot consumers clone handles instead of card views. Object views carry attachment relations (`AttachmentTargetView` for `attached_to` and host `attachments`), engine-derived `buffs` strings, and `command_tax` on command-zone commanders. Stack views (`StackObjectView`) carry `ability_text` (printed ability wording for abilities on the stack, `None` for spells). `GameMetadata` owns one closed `terminal: Option<GameTerminal>` (`Finished { outcome }` / `Aborted { error }`), and `GameMetadata::status()` derives the `Running | Finished | Aborted` label; `GameActionsView::Terminal` and `UpdateEvent::GameFinished` carry the same closed `GameTerminal`.
- Game action choices, typed submissions (including `ManaPaymentAction::Auto`, `PassUntil`, `GameActionChoices::is_mechanical_cost`, `PendingGameAction::submission_is_significant`, `PendingGameAction::parse_submission` into a proof-carrying `AcceptedGameAction`, and `PendingGameAction::default_submission` for action-deadline fallbacks), optional `expires_at` on pending actions, typed `ActionRejection` / `InvalidAttackersReason` values for rules-engine rejections that leave the pending action open, messaging/update events, and history types. `GameActionPayload` serializes to the tagged wire shape (`kind` + snake_case fields) for archive export. Text choices use the closed `TextRule` (`Any | KnownNames(Vec<String>)`), color choices use `ColorConstraint` (`Any | SameColor | DistinctColors`); both validators and default fallbacks share those types. `Targets` validation assigns submitted targets per requirement, enforcing per-requirement min/max, uniqueness within a requirement, legal target sets, and the shared `additional_target_budget`. Priority submissions match the offered action's explicit `index`, and `PriorityActionView` exposes predicate helpers (`is_pass_priority`, `is_activate_mana_ability`, `is_routine_priority_action`, `is_pregame_action`). `PendingGameAction::prompt()` derives the prompt from the choices instead of storing a duplicate copy.
- `SimulatorRevision` (`LegacyV1`, `SkipPolicyV1`, `AutoResolveV1`, `BoundedMenuV1`, `QaFixesV1`, `PacingV1`) recorded on committed actions and persisted setups, plus `SimulatorRevisionSegment` overrides and `GameSetup::resolve_legacy_action` timestamp cutoffs for unversioned legacy action logs. `SimulatorRevision::profile()` is the single capability table (bounded menu, proven offers/filter, single-answer auto-resolution, auto-pass, QA fixes, skip-rule set). `PacingV1` is current: it keeps `QaFixesV1` behavior and only offers priority actions whose payment was proven. `QaFixesV1` keeps `BoundedMenuV1` behavior and enables the QA fixes (no prompts for eliminated seats, live-object candidate filtering, one-prompt repeated optional triggers, active-player trigger-batch skipping, auto-resolved blocker history note, and `next_stack_change` waiting for a new stack object). Legacy setups with no explicit revision still infer `AutoResolveV1`/`LegacyV1` from `priority_prompt_policy`. `GameSetup` stores per-seat `SeatSetup` entries (deck input, optional deck/player names and greeting, `silent`, optional original `deck_source`); `GameSetup::validate()` checks seat count (2..=4) and provenance; `GameSetup::revision_provenance()` returns the closed `RevisionProvenance` (`Legacy` vs `Versioned`) and rejects a revision without a policy.
- `PriorityPromptPolicy` in `GameSetup` (persisted per game; legacy records default to `Legacy`) and `MessageRoundTrigger` (`manual | turn_start | round_boundary | significant_event`) on message round views
- `GameActionsView::MessagePending` for seats holding message priority, `GameActionsView::Eliminated` for an eliminated seat while the game still runs, and `TableTalkMode` (`Off | TurnStart | RoundBoundary | SignificantEvent`) in `GameSetup` with `TableTalkMode::label()` for wire labels. `GameSetup` also carries a per-game `tts` setting (`NarrationSettings`: `Disabled` or `Enabled { speed, instructions }`); missing values fall back to the server defaults.
- `SeatSetup::deck_source` records each seat's original import source for archives; `GameSetup::public_deck_sources()` keeps only public `http(s)` URLs and redacts local file paths
- History `GameHistoryEvent` carries optional `amount` for damage/life events and resulting `life` for life events; `GameActionPayload` and numeric IDs serialize for export
- Append-only `GameTimeline` contract with an in-memory implementation, role-filtered history pagination, seat-scoped thought queries (`thoughts_page` and `latest_thoughts`), `latest_thought_id` for restart-safe thought numbering, and `remove_events_after` for trimming post-abort journal entries during legacy recovery
- Async storage traits (`async_trait`) — `GameStore` with metadata updates, committed action-log reads/removal, and paginated records; `ThoughtStore` with `record_thought()` returning `ThoughtRecordOutcome` (`Recorded` when a store owning both tables committed the thought row and timeline event atomically, `ThoughtOnly` fallback for separate stores); `MessageStore` with full per-game message reads and `message_page` (forward `after` or newest `latest` windows); `MessageAudioStore` for the content-addressed narration clip cache (`CachedMessageAudio`); `MessageNarrator` for optionally pre-synthesizing a table-talk narration clip before the message submission resolves, taking `NarrationSettings` (disabled, or enabled with optional speed/instructions overrides); plus `GameTimeline` — implemented outside this crate
- `CoreError::GameNotResumable` for games that are finished, aborted, or not otherwise resumable, and `CoreError::GameNotReplayable { reason }` for action logs requiring unsupported simulator revisions

## Boundaries

- Must not depend on simulator, producer, renderer, adapter, or concrete store crates.
- No MCP/wire DTOs or `serde_json::Value`; adapters own transport payloads and serialize core views.
- No concrete persistence implementation; `agent-knights-store` implements the traits.

## Modules

| Module       | Contents                                                                                                                                                                                                                        |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ids`        | Newtype identifiers and display/parse conversions                                                                                                                                                                               |
| `error`      | `CoreError`, `PaginationError`                                                                                                                                                                                                  |
| `scope`      | `SeatScope`                                                                                                                                                                                                                     |
| `roles`      | `TokenRole`, `ViewerRole`                                                                                                                                                                                                       |
| `pagination` | Page request types and `next_offset`                                                                                                                                                                                            |
| `setup`      | `GameSetup` + per-seat `SeatSetup` entries (optional message/action timeouts, table-talk mode, TTS enable/speed/instructions overrides, prompt policy, revision; `lazy_priority_seats`; `SimulatorRevision::uses_auto_passes()` gates lazy seats to auto-pass revisions) |
| `metadata`   | `GameStatus`, `GameOutcome`, `GameTerminal`, `GameMetadata`, `GameListPage`, `turn_position`                                                                                                                                    |
| `state`      | Role-filtered game state view structures (shared `Arc` hand/library slices)                                                                                                                                                     |
| `actions`    | Pending actions, choice shapes, typed payloads, significance, `GameActionsView` (closed `Terminal(GameTerminal)`)                                                                                                               |
| `messaging`  | Messages, message rounds, `Arc`-shared update events/batches                                                                                                                                                                    |
| `narration`  | `NarrationSettings`, `MessageNarrator` pre-synthesis hook, and TTS speed bounds for table-talk narration clips                                                                                                                                                             |
| `history`    | Thoughts, history payloads, event visibility, history pages                                                                                                                                                                     |
| `timeline`   | `GameTimeline`, `InMemoryGameTimeline`, role-filtered history and seat thought queries                                                                                                                                          |
| `tokens`     | JWT config, signer/verifier, compact seat handles, claims, typed tokens                                                                                                                                                         |
| `storage`    | Persistence record types and storage traits                                                                                                                                                                                     |

## Token model

- Claims: `iss`, `game_id`, `role`, optional `seat` (seat role only), `iat`, `exp`, `jti`.
- HS256 only; verification checks signature, expiry, issuer, game id, and role/seat consistency with zero leeway.
- `TokenConfig::ephemeral()` generates a process-local signing secret for local v1; use an explicit secret for persistent/hosted deployments.
- Token wrappers and `SeatHandleToken` redact their values in `Debug` output. The verifier trims whitespace/quotes and a leading `Bearer ` prefix; invalid credentials report an actionable error message.
- Seat handles embed the full game id in base32 plus seat, expiry, and a truncated HMAC-SHA256 tag, so verification needs no storage lookup and expires/tamper checks match JWTs. They are accepted anywhere `Token`/`SeatToken` is verified; admin and spectator tokens remain JWTs.

## Timeline and visibility

- Events carry `EventVisibility` (`Public`, `Seat(SeatId)`, `FullOnly`); public viewers see only public events, seats see public plus their own events, and spectator/admin see everything.
- `InMemoryGameTimeline` assigns monotonic `TimelineSeq` per game from a per-game counter (removing events never reuses a sequence), and filters before paginating so totals and `next_offset` reflect the caller's role without cloning the full visible history.
- `GameTimeline::thoughts_page` reads `ThoughtRecorded` entries for one `SeatScope`, ordered by `ThoughtId` and paged by `after`/`limit`.

## Testing

```bash
cargo test -p agent-knights-core
cargo fmt --all --check
```
