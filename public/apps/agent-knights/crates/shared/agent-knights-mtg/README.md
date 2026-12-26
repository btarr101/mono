# agent-knights-mtg

> Magic: The Gathering domain support for Agent Knights.

Owns the card catalog/sync, deck import/validation, typed decision mapping, and the engine-driver boundary around Ironsmith.

## Status

P2 implemented: card catalog caching, Scryfall bulk sync, deck parsing/import/validation, typed decision choices/replies, raw state/event extraction, and the Ironsmith engine bridge.

## Modules

| Module     | Contents                                                                                                                                                                                |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `catalog`  | Shared cached `CardCatalog`, lazy streaming card loading, on-demand parallel compilation, alias lookup, `CardDeckRules` from oracle text, borrowed `with_card` access                   |
| `sync`     | Scryfall bulk oracle-cards download and conversion to JSON array                                                                                                                        |
| `deck`     | Decklist parsing, Commander validation (`CopyLimit`, MDFC faces), resolved decks, prepared `EngineSetup` (one batched catalog load per setup), shared canonical decklist formatter      |
| `import`   | Deck input resolution for raw text, files, Moxfield, and Archidekt URLs (local file reads require a known deck extension and a 1 MB cap)                                                |
| `decision` | Ironsmith decision contexts -> core `GameActionChoices`; core payloads -> typed `EngineReply` (`to_engine_reply_accepted` for proof-carrying live replies)                              |
| `state`    | Raw `EngineSnapshot` extraction (public + hidden zones), stack (including ability wording), combat, attachments, buffs, and command tax; missing objects are omitted                    |
| `event`    | Incremental raw game-event extraction with a cursor; stable `event_kind_label`, `RawGameEvent::default_visibility`, `amount` on life/damage events, and resulting `life` on life events |
| `error`    | Typed `MtgError` payloads for catalog/sync, deck parse/validation/import, setup, engine launch, replay divergence, and I/O (with wrapped source errors and preserved display text)      |
| `engine`   | `EngineDriver`, `EngineSession`, `EngineEvent`, `IronsmithEngine`, `FakeEngineDriver`; split into `engine/mod.rs`, `engine/bridge.rs`, `engine/fake.rs`, and `engine/validation.rs`     |

## Engine boundary

- `IronsmithEngine` runs each game on a dedicated OS thread; events cross to callers over `tokio::sync` channels, while decision submissions and commit acknowledgments use synchronous `std::sync::mpsc` handshakes between the engine thread and the submitting caller. Pending decision waits poll the stop flag with a short timeout, so `EngineSession::shutdown` joins without hanging while a decision is pending in either the real or fake engine.
- Decisions surface as core `PendingGameAction` values with a snapshot and an `EngineDecisionResponder` for submitting a typed `GameActionPayload`. `submit_with_commit` validates the reply on the engine side before invoking the caller's commit closure: a `DecisionVerdict::Rejected(ActionRejection)` leaves the same pending decision open for a corrected submission, and only `Accepted` commits and acknowledges. `validate_reply` exhaustively matches validation kinds against reply types (mismatched reply kinds reject with `WrongResponseType`), and attacker/blocker declarations are validated by applying them to a cloned game/combat state with Ironsmith's own declaration rules (including CR 508.1d attack-requirement maximization). Every validation failure maps to a typed `ActionRejection`; no failure is converted to acceptance.
- The engine bridge auto-pays unambiguous mana plans (no seat prompt), auto-passes priority windows whose only options are pass/mana abilities, and auto-resolves single-answer decisions under revisions whose profile enables it (forced booleans/numbers, one-object/one-option/one-target/one-item-order choices, forced distributions/counters, empty partitions/proliferations/attacker/blocker declarations, and forced single-option color choices); blocker auto-resolution is gated by that same revision capability, and `ManaPaymentAction::Auto` is also accepted explicitly. `pass_until` (`phase_end | turn_end | next_stack_change`) is accepted on priority windows with `pass_priority` and stores a per-seat auto-pass window that expires on phase/turn/stack changes; under `QaFixesV1`, `next_stack_change` only expires when a new stack object appears or the turn ends, so resolving an existing trigger batch does not re-wake the seat. Snapshots report `round` + `turn` (turn within rotation) derived from the engine's monotonic turn number.
- `QaFixesV1` bridge behavior: decisions addressed to a seat that already lost/left the game are auto-resolved without creating a pending action (decline/empty/neutral replies); object candidates whose objects are gone or owned by a departed player are filtered out; a repeated identical optional trigger (same turn/phase/step/seat/source/description) reuses the first answer instead of prompting again; non-active seats skip priority during an active-player multi-trigger stack batch; auto-resolved declare-blockers emits a public `DeclareBlockersAutoResolved` history event. Older revisions keep their historical prompt output for replay determinism.
- `EngineEvent::Events` streams new raw events as decisions are requested, so callers can update live public history before a turn completes. Event extraction tracks a per-turn cursor that resets whenever a new turn starts.
- `FakeEngineDriver` scripts decisions/turn/finish events and records submitted replies for `agent-knights-game` tests; `FakeEngineStep::DecisionRejectedOnce` scripts one recoverable rejection before accepting a corrected submission.
- `EngineSetup::priority_prompt_policy` controls the bridge's priority prompting. `Legacy` asks on every offered window (pre-existing behavior); `SkipEmptyStackPasses` skips non-active empty-stack windows except declare-blockers and end-step last-chance windows, collapses identical consecutive empty-stack prompts across steps within a turn after a pass (keyed on non-pass action kinds/labels, not phase), and honors per-seat `pass_until` auto-pass windows. Proven-offer priority filtering follows the revision profile's `proven_offers` capability (`PacingV1`), not the prompt policy, so old skip-policy logs are not filtered and `PacingV1` keeps filtering even under `Legacy`. Because prompt skipping changes the committed action log, the policy is persisted with the game so old logs replay under `Legacy`. Set `AGENT_KNIGHTS_TRACE_PRIORITY=1` to log every priority prompt with seat, turn, phase, step, stack size, and offered action kinds.
- `EngineSetup::lazy_priority_seats` (with the `ironsmith-menu-skip` feature) installs Ironsmith's thread-local `set_priority_menu_skip` hook on the engine thread. For those seats the engine passes without building a menu on other players' empty-stack windows and while the seat's own object tops the stack, the windows where skipping the bridge can't change what it remembers. The hook and the bridge share one `PriorityPassMemory`, so the bridge's empty-stack pass signatures and `pass_until` windows stay exact. Lazy seats need a simulator revision with auto passes (`SimulatorRevision::uses_auto_passes`, i.e. `AutoResolveV1` or newer): `prepare_engine_setup` rejects setups whose revision or any revision segment is `LegacyV1`/`SkipPolicyV1`, and `spawn_replay` rejects lazy seats when any replayed action uses a legacy revision. Without the feature the field is ignored.
- `EngineDriver::spawn_replay(setup, actions)` resumes a saved game deterministically: recorded `ReplayAction`s (including per-action `simulator_revision` and `priority_prompt_policy`) are validated against the live decisions (seat and `parse_submission`) and fed back through the decision bridge, while intermediate events, turn completions, and finish events are suppressed so persisted history is not appended twice. It emits `EngineEvent::ReplayProgress { replayed, total }` after each consumed action and stops at the first unresolved pending decision; divergent seats/payloads return `EngineEvent::ReplayFailed` with `MtgError::ReplayDivergence` (including the recorded simulator revision), and leftover actions return `MtgError::ReplayUnusedActions`.
- Replay behavior profiles are selected from the next recorded action's revision: `LegacyV1` (pre-skip prompt everything), `SkipPolicyV1` (`49858c9` skip rules and signature, no single-answer auto-resolution), `AutoResolveV1` (`9ca11ce`+ single-answer auto-resolution, expanded skip rules, `pass_until`), `BoundedMenuV1` (`AutoResolveV1` plus Ironsmith bounded priority-menu analysis), `QaFixesV1` (`BoundedMenuV1` plus the QA fixes above), and `PacingV1` (current: `QaFixesV1` plus proven-only priority offers so unaffordable phantom casts/activations stop waking seats). The engine thread toggles Ironsmith's thread-local menu policy to match the active revision's `SimulatorRevision::profile()`: `BoundedMenuV1` enables `set_priority_analysis_bounded(true)` with a 128-unit proof budget, `PacingV1` additionally marks all players proven-offers-only, and older revisions stay on exact payment-proof menus so legacy action indexes replay unchanged. The policy is synced before the first decision and after each consumed replay action (and when replay hands off to live play).
- `prepare_engine_setup` takes `Arc<CardCatalog>` and resolves all deck inputs (files read with `tokio::fs`) before calling `CardCatalog::ensure_cards` once for every deck's cards, avoiding one full catalog scan per seat (the real catalog is ~200MB). Parsing, catalog streaming, and validation run in `tokio::task::spawn_blocking` so game creation stays off the async runtime. `prepare_engine_setup_with_progress` exposes `SetupProgress` callbacks (`resolving_decks`, `loading_cards`, `validating_decks`) for background creation progress; `prepare_engine_setup` delegates with a no-op callback.
- Deck validation derives per-card copy limits from oracle text (`any number of cards named …` is unlimited; `up to N`/`up to <word>` caps at N; basics are always unlimited) so legal non-singleton Commander cards like Nazgûl and Relentless Rats pass while over-limit or duplicate Sol Rings fail. Commanders must match CR 903.3 — legendary creature cards, legendary Vehicles, legendary Spacecraft with power/toughness, or cards that say they can be your commander — so planeswalker commanders like Estrid, the Masked and Vehicle commanders like Jackdaw validate too. Modal DFCs (`modal_dfc` layout) are linked non-transforming faces with combined face color identity via aliases, so both `Front // Back` and front-face-only decklist lines validate.
- Raw event extraction records `amount` for damage/life events and reconstructs resulting `life` by walking life-changing events backwards from the engine's current totals. Player damage carries `amount` only; the follow-up `LifeLossEvent` owns the life delta so one hit is not reported twice.
- `ResolvedDeck::to_decklist()` emits canonical, deterministic decklist text so persisted setups re-import identically without network access.
- Role filtering/redaction stays out of this crate; callers filter raw snapshots into public/seat/full views. Missing object ids are omitted from snapshots instead of fabricating a placeholder object. Battlefield object snapshots expose Ironsmith attachment relations (`attached_to` / host `attachments`), concise `buffs` (non-counter P/T modifier plus newly granted short ability labels), and `command_tax` (`2 * commander_cast_count`) on command-zone commanders. Stack ability entries carry `ability_text`: activated abilities resolve their printed line from the source snapshot or live characteristics, triggered abilities match the stack entry's trigger identity to the source ability, and unresolved abilities fall back to an effect summary; spells leave it `None`. Public choice labels avoid Rust `Debug` formatting: counter names/descriptions use `CounterType::description`, and mana-payment warnings map to stable strings; `MtgError` carries typed error payloads (`InvalidActionReason`, `CatalogError`, `DeckParseError`, `DeckValidationError`, `DeckImportError`, `EngineError`, `ReplayDivergenceReason`, `IoError`) with wrapped sources and preserved display text.

## Performance notes

- `CardCatalog` is shared and caches compiled definitions across games; loading streams the card file once per `ensure_cards` call, keeps the records that name a requested card, compiles them on worker threads (256 MiB stacks, results in catalog order so the first error matches sequential loading), and does not hold locks while compiling.
- The engine thread runs on a 256 MiB stack (`ENGINE_STACK_SIZE`). Ironsmith guards deep recursion with `stacker` red zones of up to 32 MiB; on the default 2 MiB stack every guarded payability check mapped a fresh stack segment, which made the engine about 5.6x slower.
- `patches/ironsmith-payment-speedups.patch` (opt-in, see [`patches/README.md`](../../../patches/README.md)) caches payment answers in Ironsmith and adds a quick "can't pay" bound: about 50x less engine time on `bench_game`.
- Event extraction tracks a per-turn cursor instead of re-scanning the entire event history every turn; the cursor resets at turn start because Ironsmith swaps in a fresh turn history.
- Engine state stays on the engine thread; only snapshots and decision payloads cross the channel boundary.
- Priority menus for current games use Ironsmith's bounded menu with a 128-unit proof budget instead of exact affordability search; exact searches on a fresh main phase with an unaffordable commander/spell could stall for seconds. Older revisions keep exact menus for replay compatibility.

## Features

- `ironsmith-menu-skip`: enables `lazy_priority_seats` menu skipping. Needs an Ironsmith with `game_loop::set_priority_menu_skip` (the patch above); compiling it against stock Ironsmith fails.

## Benchmark

`examples/bench_game.rs` plays a fixed-seed four-seat game with a scripted heuristic and prints a trace hash plus decision timings, so engine changes can be checked for identical games and timed:

```bash
cargo run --release -p agent-knights-mtg --example bench_game -- <cards.json> 300 820001 <deck1> <deck2> <deck3> <deck4>
```

`BENCH_DUMP=1` prints every decision; `AGENT_KNIGHTS_BENCH_LEGACY_PROMPTS=1` uses the `Legacy` prompt policy.

## Boundaries

- Depends only on `agent-knights-core` among shared crates.
- Must not depend on simulator services, adapters, producer, renderer, or concrete stores.

## Testing

```bash
cargo test -p agent-knights-mtg
```

Tests cover fixture catalog loading, deck parsing, Moxfield/Archidekt payload parsing, decision choices and payload conversion, fake-engine scripting, Ironsmith smoke games, and replay (event suppression, progress events, pending-decision reproduction, full-game determinism, divergence/unused-action errors).
