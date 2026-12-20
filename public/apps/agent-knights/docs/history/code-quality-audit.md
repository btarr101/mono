# Agent Knights code quality audit

Date: 2026-12-20
Branch: `refactor/code-quality-audit` (from `fix/qa-bug-report-e774-fbdd` / `dec6dd9`)
Scope: `public/apps/agent-knights` Rust crates, adapters, and React client
Mode: read-only audit; findings are ordered by impact within each area.

## Highest priority (correctness, security, data integrity)

1. **Engine shutdown can hang on a pending decision** — `crates/shared/agent-knights-mtg/src/engine.rs:214-219, 1226-1247`. `EngineSession::shutdown` sets the stop flag and joins the engine thread, but the engine thread can be blocked in `submission_rx.blocking_recv()`; the stop flag is never observed. Fix: wake/cancel the decision wait on stop (select on stop channel, drop responder, or timeout) before joining.
2. **Reply validation can accept malformed/unexpected replies** — `crates/shared/agent-knights-mtg/src/engine.rs:755-790, 807-859`. `validate_reply` returns `Ok(())` for mismatched validation/reply combinations; attacker/blocker validation maps unrecognized engine errors to `Ok(())`. This can commit an action the engine later rejects. Fix: exhaustive validation-kind × reply match and map every failure to a typed `ActionRejection`.
3. **Blocker auto-resolution is not gated by revision profile** — `crates/shared/agent-knights-mtg/src/engine.rs:1395-1422`. `decide_blockers` always auto-resolves empty blockers even for legacy revisions, unlike `decide_attackers`/other decisions. This changes replay decision consumption for old logs. Fix: gate on the same revision capability as other auto-resolution.
4. **Priority proven-offer filtering is gated inconsistently** — `crates/shared/agent-knights-mtg/src/engine.rs:60-69, 1536-1583`. Global Ironsmith proven-offer policy follows `uses_proven_offers()`, while `filter_proven_priority_context` follows `skip_empty_stack`/policy; a `Legacy` policy on `PacingV1` gets different filtering, and old skip-policy revisions can be filtered unexpectedly. Fix: one revision capability profile drives all filtering, and remove the unreachable `LegacyV1` arm.
5. **`Colors` choice admits contradictory flags and illegal fallback** — `crates/shared/agent-knights-core/src/actions.rs:94-101, 461-495, 756-779`. `same_color` and `distinct_colors` are independent booleans; `default_submission` can repeat `available_colors[0]` when `distinct_colors` requires more distinct colors than available, producing a fallback its own validator rejects. Fix: closed `ColorConstraint` enum and validated fallback construction.
6. **`Targets` validation does not enforce per-requirement counts/assignment** — `crates/shared/agent-knights-core/src/actions.rs:557-598`. Multi-requirement submissions are checked against the union of legal targets and summed totals only; duplicates/per-requirement budgets can slip through. Fix: validate each requirement independently, including uniqueness and `additional_target_budget`.
7. **In-memory timeline can reuse `TimelineSeq` after `remove_events_after`** — `crates/shared/agent-knights-core/src/timeline.rs:67-79, 171-179`. `seq = events.len() + 1`; removing middle events then appending reuses an existing sequence. Fix: per-game monotonic next-sequence counter separate from vector length; add remove-then-append test.
8. **Seat handle HMAC tag is only 4 bytes; production `expect` panics** — `crates/shared/agent-knights-core/src/tokens.rs:290-333, 392, 421`. 32-bit tag weakens stateless credential forgery resistance; HMAC/UTF-8 `expect` can panic in request paths. Fix: longer tag (versioned format) and typed error returns.
9. **Create/Resume jobs admit impossible state combinations** — `crates/simulator/agent-knights-game/src/create.rs:10-64`, `resume.rs:9-67`. Parallel `state` + `phase` enums, `created: Option`, `message: Option`, and progress fields can disagree (`Ready` + `created: None`, `Creating` + `phase: Failed`, etc.). Fix: one closed state machine per job (`InProgress(Phase) | Ready(Created) | Failed(String)`), share a generic job state between create/resume.
10. **Resume status can report Ready before replay finishes** — `crates/simulator/agent-knights-game/src/service.rs:259-264, 472-474`. `resume_game` checks live game before the resume job map, while `resume_status` checks the map first; the game is inserted into `games` before `wait_until_ready`. Fix: check the job map first in both methods and publish the game only after replay readiness.
11. **Thought journaling holds one global mutex across awaits; writes are non-atomic** — `crates/simulator/agent-knights-thoughts/src/service.rs:27, 65-132`. A single `Mutex<HashMap<SeatScope, u64>>` is held across timeline read, store append, and timeline append; all games/seats serialize behind it, and a failure between writes diverges store/timeline and allows ID reuse. Fix: per-scope locking/sequence or one transactional write path; don't hold locks across I/O.
12. **Message sending holds `message_lock` across store I/O and duplicates round transitions** — `crates/simulator/agent-knights-game/src/game.rs:540-673`. `send_message` is ~130 lines, holds the message lock across `append_message().await`, and round advance/close logic is copied in `send_message`, `pass_message_priority`, and `expire_message_priority`, with `.expect("round checked above")`. Fix: move transitions onto `ActiveMessageRound` and persist outside the lock or reserve/commit explicitly.
13. **Terminal game transitions are duplicated and `shutdown` is silent** — `crates/simulator/agent-knights-game/src/game.rs:1233-1422`. `finish`, `fail`, `fail_replay`, and `admin_end_game` repeat status/outcome/error/clear/update/persist blocks; `shutdown` mutates in-memory status to `Aborted` without emitting updates or persisting despite the comment. Fix: one `terminate(...)` helper.
14. **Pending action scope/ID validation duplicated three times** — `crates/simulator/agent-knights-game/src/game.rs:416-538`. Same terminal/action-id/seat checks repeated in `submit_game_action`, `commit_accepted_action`, and timeout path; payload cloned twice. Fix: `PendingActionState::verify(seat, action_id)` / one verified-take helper.
15. **Frontend `groupBoard` drops meaningful state** — `client/src/game/game-format.ts:97-123`. Group key ignores counters, power/toughness, buffs, and attachments; same-named permanents with different state collapse and show the wrong stats. Fix: include all display-affecting characteristics in the group identity.
16. **Frontend `ProseText` regex mis-highlights and rebuilds on every render** — `client/src/components/ProseText.tsx:17-32`. No word boundaries means a player named `Al` matches `Also`/`Alice`; Maps/Sets/sorted regex are rebuilt for every rendered history/thought/message item. Fix: memoize compiled pattern keyed by names and add boundaries.
17. **Frontend `GamePage` loses seat-view pending actions** — `client/src/pages/GamePage.tsx:54-64`. `resolveGameState` returns `fullState: null` for `seat`, discarding `SeatGameState.pending_game_action` even though the server sends it. Fix: normalize all state variants into one resolved model carrying pending action and optional hidden state.
18. **Frontend live polling can overwrite newer SSE snapshots** — `client/src/hooks/useGameLive.ts:43-75, 104-113`. `refresh()` has no sequence/generation guard, so a late poll response can call `setState` after an SSE update with older data. Fix: monotonic snapshot/request guard.
19. **Web login rate limiting trusts `X-Forwarded-For` and splits lock/accounting** — `web/src/server.rs:283-291, 367-390`. Missing header buckets everyone under `"local"` (global lockout); header can be spoofed to bypass limits; separate locks make concurrent accounting non-atomic. Fix: peer/trusted-proxy key and one atomic state transition.
20. **MCP admin auth defaults to trusted local when HTTP context is absent** — `mcp/src/auth.rs:20-36, 43-57`. Missing `http::request::Parts` fails open; Bearer scheme parsing differs from web. Fix: default-deny unless explicitly constructed trusted-local, and one shared case-insensitive Bearer parser.

## Architectural / design smells

- **Near-total DTO/mapping duplication between adapters** — `web/src/dto/responses.rs` (1824 lines) and `mcp/src/dto/responses.rs` (1782 lines) are ~97% identical; drift already exists in status/detail shapes. Extract a shared wire/DTO crate or module; adapters keep only transport-specific projections.
- **Agent behavior logic lives in adapter DTO conversion** — `significant_hint` / `submission_template` / `next_step` duplicate core significance rules and embed MCP guidance in web responses. Move derivation to core/shared agent view; adapters serialize.
- **MCP request schemas mark required args optional** — `mcp/src/dto/requests.rs:50-52, 96-146`; `game_id`/`seat_token` are `Option` in schema but rejected at runtime; `get_create_status` reuses `ResumeGameRequest`. Use non-`Option` required fields and dedicated request structs.
- **MCP error flattening** — 45+ `.map_err(|e| e.to_string())` in `mcp/src/server.rs` erase auth/not-found/conflict/validation distinctions. Use a typed tool error retaining core/game errors.
- **Overlong mixed-responsibility server/engine files** — `web/src/server.rs` (796), `mcp/src/server.rs` (593), `mtg/src/engine.rs` (2058) mix transport, auth, domain, and lifecycle concerns. Split into cohesive modules.
- **Engine module mixes too many responsibilities and fake/real replay paths differ** — `mtg/src/engine.rs`; fake driver replay does not run real bridge validation the same way. Share replay/validation code; split `session`, `replay`, `bridge`, `validation`, `setup`.
- **Parallel setup arrays** — `core/src/setup.rs:168-200` (`decks`, `deck_names`, `player_names`, `greetings`, `silent_seats`, `deck_sources`) encode per-seat config as parallel vectors with partial length validation. Model `SeatSetup` entries.
- **Revision capability logic spread across many matches** — `core/src/setup.rs`, `mtg/src/engine.rs:676-700, 1111-1119, 1539-1583`. Create one revision profile/capability table; `LegacyV1` arm inside skip block is unreachable.
- **Revision + policy provenance stored as two independent `Option`s** — `storage.rs`, `setup.rs:186-191`, SQL schemas. Partially populated rows are representable and replay silently guesses. Use a closed `Versioned`/`Legacy` provenance enum.
- **Parallel outcome/error/status fields** — `EngineOutcome`, `EngineEvent::Finished`, `GameMetadata` represent completion with independent `outcome: Option`, `error: Option`, `status`. Model one closed terminal state.
- **Magic action-kind strings across core/engine/adapters** — `core/src/actions.rs:268, 635-640`, `mtg/src/decision.rs`, `engine.rs:596-608`. Define shared `LegalActionKind` enum and predicates instead of comparing `"pass_priority"`/`"cast_spell"` strings.
- **`GameActionPayload` submission validation duplicated in `to_engine_reply`** — `core/src/actions.rs:258-625` vs `mtg/src/decision.rs:583-703`. Make conversion infallible for `AcceptedGameAction` or return proof-carrying context.
- **Thoughts have two independent persistence models** — `ThoughtStore` (`thoughts`) and `HistoryPayload::ThoughtRecorded` (`timeline_events`) duplicate data and can disagree; `remove_events_after` must clean both. Pick one source of truth or write both atomically.
- **Store DTO type system duplicates core types** — `store/src/dto.rs` (~987 lines) hand-mirrors nearly every core enum/struct with conversion pairs. Derive serde on stable core types or use versioned wire DTOs.
- **SQLite/Postgres drift** — `store/src/sqlite.rs` and `postgres.rs` duplicate visibility SQL, row decoding, paging, and six near-identical migrations; SQLite interpolates limits whereas Postgres binds. Extract dialect helpers/shared migration definitions and parity contract tests.
- **`UpdateLog` unbounded and O(total) per poll** — `game/src/updates.rs:25-73`. Stores all events forever, linear-scans and deep-clones on each stream wake. Use bounded ring/per-audience log, prune by client cursors, or `Arc` payloads.
- **`Game::new` takes 14 positional parameters** — `game/src/game.rs:141-156`; same-typed params can be transposed; create/resume construction duplicated. Introduce `GameParams`/`GameConfig`.
- **Create/resume job maps never evict finished jobs** — `game/src/service.rs:93-106, 281-296` keep `CreatedGame` clones/tokens/games forever. Add TTL/eviction or drop token payloads after handoff.
- **Infallible view methods return `Result`** — `game/src/handle.rs:24`, `game/src/game.rs:299-332, 393`. Return plain values for deterministic state views; keep `Result` for I/O/validation.
- **Seat-token/viewer duplicate logic and four wrapper types** — `game/src/handle.rs:26-47, 127-180` vs `game.rs:285-297`. Collapse to one viewer scope model and shared claims conversion.
- **Pending action deadline projection/mirroring and detached timer tasks** — `game/src/game.rs:66-115, 799-814, 1121-1157`. `expires_at` is a stored projection of `deadline`; timer tasks compare timestamps instead of generations and are never cancelled. Compute projection, add generation token, store/abort timer handles.
- **Create/resume status construction duplicated and progress models differ** — `game/src/service.rs:117-125, 344-354`. Share constructors/progress model.
- **Store errors swallowed in `persisted_action_count`** — `game/src/service.rs:357-367` turns errors into `0` and reports 100% ready counts. Propagate or return `Option`.
- **`active_seat_count(...).max(1)` hides zero active seats** — `game/src/game.rs:1501-1507`. Return real count; callers check `>= 2` explicitly.
- **Cursor epoch packed with raw shifts and UUID truncation** — `game/src/updates.rs:44-56`, `service.rs:468`. Add explicit epoch/counter constructors/accessors and named epoch generator.
- **Duplicate store setup match in simulator constructors** — `simulator/src/simulator.rs:86-115`. Extract `open_store`.
- **CLI duplicates web/all wiring; silent SQLite/Postgres precedence** — `bins/agent-knights-simulator/src/main.rs:110-195`. Extract shared network server builder; reject conflicting store flags explicitly.
- **`game/src/game.rs` action-decision/terminal/message transitions are all in one 1536-line file** — split pending action machine, message rounds, terminalization, history recording into modules.
- **Web/MCP `TableTalkModeRequest` and `GameSetup` construction duplicated with divergent defaults** — web vs MCP pass different `table_talk` defaults. Share a wire enum/builder.

## Additional backend findings

- `ActionRejection::from_attackers_message` classifies errors by substring matching engine text — map typed engine error variants directly.
- `Text` choice stores `require_known_value` + `allowed_names` independently; `require_known_value=true` with `None` silently allows anything — use `TextRule` enum.
- `PendingGameAction.prompt` is a public duplicated copy of `choices.prompt()` — derive/private it.
- Priority validation checks positional `action_index < len` instead of the offered action's explicit `index` — make index opaque/dense or validate against offer.
- `MAX_PAGE_LIMIT` exists but `validate_limit` only rejects zero — enforce cap centrally (web clamps, MCP errors).
- `CoreError::Storage(String)` loses source/context; domain errors include display guidance copy — structure persistence errors and keep presentation in adapters.
- `object_view` fabricates a placeholder object on seat 0 when an id is missing — return `Option`/skip or explicit removed marker.
- `choices_*` take unused `&GameState`; `source` is sometimes raw id string, sometimes name — clean signatures and standardize source/my source_name.
- `catalog.rs` copy-limit parsing is substring/prefix heuristics with words only to twenty and per-lookup `CardDefinition` clone — prefer structured metadata or explicit table and borrowed/Arc definitions.
- `DeckImporter::resolve` reads any single-line input matching an existing local path; canonical decklist formatting duplicated in importer/deck — restrict file inputs and share one formatter/parser pair.
- `snapshot()` deep-clones hands/libraries per decision and seat conversions use unchecked `as u8` — trim/borrow snapshot data and checked conversions.
- `state.rs` duplicates core view types (`EngineTarget`/`TargetView`, `EngineAttackTarget`/`AttackTargetView`) and adds a `None` variant instead of `Option`; name helpers copied across modules — reuse core types/centralize helpers.
- `MtgError` remains mostly stringly typed — structure variants with sources/typed reasons.
- `matches!` used in production and tests despite explicit repo rule — replace with exhaustive matches/predicates.
- Public history strings use Rust `Debug` formatting (`format!("{:?}", event.kind())`) — add stable label methods.
- `event.rs` visibility classification is string-matching `"Draw" | "CardsDrawn"` — carry visibility/typed event kind; batch timeline appends.
- `EventVisibility` / state views use `redact: bool` + seat fallback sentinel — model `Public | Seat(SeatId)` viewer context.
- `store` crate depends on `agent-knights-artifacts` with no artifact code — remove dependency or implement the contract.

## Adapter/security/API findings

- Web credentials: username mismatch returns before Argon2 (timing/user enumeration); session/CSRF cookies lack `Secure`/configurable flags; UUID-derived salt. Use constant-time/dummy verify, OS RNG, configurable cookies.
- Anonymous `POST /watch` grants full spectator state and CORS allows any origin — gate watch or redact anonymous spectators; make allowed origins configurable.
- MCP `submit_game_action` validates/submits then journals thought; thought failure returns error after action committed, and payload cloned for validation — validate by borrow and make commit + journal atomic or report partial success.
- Web/MCP create-status/detail DTOs encode parallel `Option` payloads (`metadata`, tokens, `live` + `seat_lives`) that can disagree — collapse into typed ready/result variants.
- Pagination policy differs web vs MCP (`limit=0` clamped vs error) — share one policy.
- Token-leak detection is a fragile string-shape heuristic in MCP server — move token-aware detection to core with shared constants/tests.
- SSE loop serializes metadata/full state/messages to JSON and compares full strings every 500ms; serialization failure emits empty event — compare cheap cursor/version and propagate errors.
- Card index holds mutex across file parse, caches parse failure forever, clones full DTO per lookup, and allocates normalization buffers — build outside lock, retryable error state, `Arc`/borrowed views.
- Web list/detail re-fetch game handles/state and swallow failures via `ok()?`/`.flatten()` — fetch once and surface explicit unavailability.
- Stringly-typed table-talk/policy/revision labels and `pass_priority` magic literals in DTOs — serialize typed enums and add core predicates.
- `UpdateBatchDto` duplicates status/outcome/error at top level and inside metadata — single source of truth.
- Cookie parsing duplicated/heap-allocating; failure map unbounded — one cookie helper and pruning.
- MCP `get_game_updates` timeout unbounded; timeout conversion duplicated per adapter — validate/clamp centrally.
- `CreatedGameResponse` is dead code in web adapter.
- MCP prompt template replacement sequentially substitutes placeholders, so user text containing later tokens can be expanded — single-pass interpolator.
- Web error mapping leaks storage details in 500 bodies and groups statuses ad hoc — centralize exhaustive mapping and generic 500 message.
- Web/MCP tests lack direct `AdminAuthContext::verify`/`from_context_part`, rate-limit/429/XFF, create-failure, and SSE-diff coverage; request literals/polling loops heavily duplicated.
- Card face fallbacks inconsistent (`mana_cost`, `has_image` small vs normal) — one face projection.
- `viewer` JSON casts in client and non-null assertions across UI hide wire shape drift — narrow parsers/guards and checked bindings.

## Frontend findings

- `GameTable` filters battlefield for every player every render, defeating `SeatMat`'s `useMemo` — group once into a seat→cards map/selector.
- `ProseText` mis-highlight/no word boundaries and per-render regex/maps — memoize compiled pattern per names.
- `GamePage` discards seat-view `pending_game_action` — unify state view resolution.
- `useGameLive` poll vs SSE stale-response race — sequence/version guard.
- `SheetState` snapshots live objects/zones instead of IDs; open modals go stale; hidden pending sheet renders null — store view intent/IDs and derive.
- `useTalkBubbles` and `useThoughts` duplicate ~100-line timed-bubble stores; both clear `seen` on disable causing replay noise on reconnect — extract generic store and define reconnect semantics.
- `StoryPanel`/`GamePage` mirror tab visibility through an effect whose callback identity changes every message — lift/derive state and avoid sync effects.
- `CardDetailModal` renders `facts` twice and wrong "No special state" check — render once.
- `GamePage` is 638 lines with four repeated page shells and a 95-line `sheetFor` switch — extract shell and sheet host/components.
- `HistoryList`/`ThoughtsModal` sort/filter/options and `thoughtStamp` scans in render (O(thoughts × events)) — memoize derivations and index events.
- "Deciding" button interactive no-op when only metadata pending seat known — disabled/read-only when no action view.
- Error presentation inconsistent: `String(error)`/raw `error.message` bypass `apiErrorMessage` — standardize.
- Hidden-state Map built twice with unnecessary cast — compute once in selector hook.
- Player/object/target naming helpers reimplemented across components with inconsistent fallbacks — shared helpers; remove dead `seatPlayer`.
- `ResumePanel.readyNotifiedRef` never resets per `gameId` — key by game id/reset.
- `CreateGamePage` timeout validation inconsistent, creation error dead-end, phase/progress UI duplicated with `ResumePanel` — validate and unify.
- `AdminSheet` takes `diagnostics: unknown`; global `invalidateQueries()` refetches unrelated data — typed diagnostics and targeted invalidation.
- `HomePage` passes single resume mutation `isPending` to all rows and hides mutation errors — per-game pending/error.
- Dead code/unused dependencies: `mountedRef`, `reload`/`loading`, `seatPlayer`/`manaColor`, `logoLockup`, `api/index` barrel, unused packages (`@mantine/form`, `@phosphor-icons/react`, `nuqs`, `react-error-boundary`, `ts-pattern`).
- `GameSheet` modal lacks focus trap/inert background; filter/chip/tab controls missing `aria-pressed`/tablist keyboard behavior; hidden bubbles remain hit-testable — accessibility cleanup.
- Card lookup keys diverge full name vs face name; attachments bypass `CardArt` — canonical key and shared art component.
- `ActionTimer`/`RoundCard`/`TurnTimer` duplicate countdown logic and parse dates repeatedly — shared `useCountdown`.
- Palette duplicated between `theme.ts` and `app.css` and hardcoded colors/inline layout styles in TSX — single token source and classes.
- `SeatRail`/`SeatStrip` duplicate seat-summary derivation/markup — shared summary model.
- `apiUrl`/ky prefix normalization differs; card fetch falls back to Scryfall on any error; unchecked wire casts/non-null assertions — normalize base URL, restrict fallback, validate boundaries.
- Breakpoint magic number 1200 duplicated between JS and CSS; bottom tab union duplicated and selection uses if-chain — shared constants/types.
- Login page renders form during auth loading; auth errors treated as not-admin — shared auth guard/status handling.

## Test and tooling findings

- Shared test helpers (`DECK`, fixture paths, snapshot builders, wait/poll helpers, temp DB helpers) are duplicated across `p3_game`, p6/p7/p8/p9, and CLI tests; some helpers are byte-identical. Extract shared test support per crate.
- Store tests silently skip Postgres when unconfigured, share one DB with `TRUNCATE`, and don't assert revision/policy provenance round-trip or thought timeline/store consistency. Add explicit backend coverage and provenance/thought tests.
- Tests rely on fixed `yield_now()` counts and sleeps (`mcp_resume`, `p3_game`, `p7_integration`) and pin exact internal values (raw cursor `1`, exact sorted tool list). Use condition polling and behavior/subset assertions.
- `matches!` used extensively in tests despite repo idiom rule; replace with exhaustive assertions/predicates.
- `event.rs`/`decision.rs` tests hand-roll defaults that diverge from production fallback; reuse production helpers or explicit test fixtures.
- Some tests assert wiring rather than behavior (`p6_simulator` mostly facade wiring; `p9_web` repeats simulator setup helpers).
