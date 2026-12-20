# agent-knights-mtg

> Magic: The Gathering domain support for Agent Knights.

Owns the card catalog/sync, deck import/validation, typed decision mapping, and the engine-driver boundary around Ironsmith.

## Status

P2 implemented: card catalog caching, Scryfall bulk sync, deck parsing/import/validation, typed decision choices/replies, raw state/event extraction, and the Ironsmith engine bridge.

## Modules

| Module     | Contents                                                                                      |
| ---------- | --------------------------------------------------------------------------------------------- |
| `catalog`  | Shared cached `CardCatalog`, lazy streaming card loading, on-demand compilation, alias lookup |
| `sync`     | Scryfall bulk oracle-cards download and conversion to JSON array                              |
| `deck`     | Decklist parsing, Commander validation, resolved decks, prepared `EngineSetup`                |
| `import`   | Deck input resolution for raw text, files, Moxfield, and Archidekt URLs                       |
| `decision` | Ironsmith decision contexts -> core `GameActionChoices`; core payloads -> typed `EngineReply` |
| `state`    | Raw `EngineSnapshot` extraction (public + hidden zones), stack, and combat                    |
| `event`    | Incremental raw game-event extraction with a cursor (no duplicate replay)                     |
| `engine`   | `EngineDriver`, `EngineSession`, `EngineEvent`, `IronsmithEngine`, `FakeEngineDriver`         |

## Engine boundary

- `IronsmithEngine` runs each game on a dedicated OS thread with `tokio::sync` channels; blocking `DecisionMaker` callbacks wait on oneshot replies without blocking the Tokio runtime.
- Decisions surface as core `PendingGameAction` values with a snapshot and a `EngineDecisionResponder` for submitting a typed `GameActionPayload`.
- The engine bridge auto-pays unambiguous mana plans (no seat prompt) and auto-passes pass-only priority windows; `ManaPaymentAction::Auto` is also accepted explicitly. Snapshots report `round` + `turn` (turn within rotation) derived from the engine's monotonic turn number.
- `FakeEngineDriver` scripts decisions/turn/finish events and records submitted replies for `agent-knights-game` tests.
- Role filtering/redaction stays out of this crate; callers filter raw snapshots into public/seat/full views.

## Performance notes

- `CardCatalog` is shared and caches compiled definitions across games; loading streams the card file once per `ensure_cards` call and does not hold locks while compiling.
- Event extraction tracks a cursor instead of re-scanning the entire event history every turn.
- Engine state stays on the engine thread; only snapshots and decision payloads cross the channel boundary.

## Boundaries

- Depends only on `agent-knights-core` among shared crates.
- Must not depend on simulator services, adapters, producer, renderer, or concrete stores.

## Testing

```bash
cargo test -p agent-knights-mtg
```

Tests cover fixture catalog loading, deck parsing, Moxfield/Archidekt payload parsing, decision choices and payload conversion, fake-engine scripting, and a fixture-deck Ironsmith smoke game.
