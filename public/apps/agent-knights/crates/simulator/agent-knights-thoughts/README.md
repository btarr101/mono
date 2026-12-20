# agent-knights-thoughts

> Seat-scoped private thought journal for Agent Knights.

Owns `ThoughtService` and `ThoughtJournal` for recording and reading agent notes keyed by `(game_id, seat)`, appending `ThoughtRecorded` entries to the shared game timeline.

## Boundaries

- Depends on `agent-knights-core` only.
- Must not depend on the game crate or other simulator/subsystem crates.
- Thoughts never touch game state or the message board.

## API

- `ThoughtServiceConfig { token_signer, timeline, thought_store }` — shared token verifier, shared `GameTimeline`, and optional write-through `ThoughtStore`.
- `ThoughtService::journal(&SeatToken) -> Result<ThoughtJournal, CoreError>` — verifies the seat token and binds `(game_id, seat)` from the claims; spectator/admin tokens fail with `WrongTokenScope`.
- `ThoughtJournal::record(text: String) -> Result<Thought, CoreError>` — assigns a monotonic per-seat `ThoughtId` (seeding from the timeline's `latest_thought_id` after a restart), writes through to `ThoughtStore` when configured, and appends a seat-visible `ThoughtRecorded` event to the timeline.
- `ThoughtJournal::entries(ThoughtPageRequest) -> Result<ThoughtPage, CoreError>` — immediate chronological page of this seat's thoughts from the shared timeline using an `after`/`limit` cursor.

## Modules

| Module    | Contents                                                   |
| --------- | ---------------------------------------------------------- |
| `service` | `ThoughtServiceConfig`, `ThoughtService`, `ThoughtJournal` |

## Testing

```bash
cargo test -p agent-knights-thoughts
cargo fmt --all --check
```
