# agent-knights-simulator

> Simulator facade for Agent Knights.

Composes the game service, thought service, shared timeline, engine driver, and persistence for controller-driven Commander games.

## Boundaries

- Depends on `core`, `mtg`, `game`, `thoughts`, and `store`.
- Must not depend on adapters, producer, or renderer.
- Exposes services to adapters; does not own MCP or HTTP transport.

## API

- `SimulatorConfig::new(cards_path)` with builder methods:
    - `with_token_config(TokenConfig)` for signing secret / issuer / TTL
    - `with_store(StoreConfig::Memory | StoreConfig::Sqlite(path) | StoreConfig::Postgres(database_url))`
    - `with_default_max_turns(u32)`
    - `with_default_message_timeout(chrono::Duration)` (default 60s)
    - `with_default_action_timeout(chrono::Duration)` (default 120s; zero disables auto-resolution)
    - `with_deck_importer_user_agent(String)`
- `Simulator::from_config(config).await` builds the default Ironsmith engine driver (async so Postgres storage can connect through its pool).
- `Simulator::with_engine_driver(config, driver).await` builds the same services with an injected `EngineDriver` (used by tests).
- `Simulator::game_service()` / `Simulator::thought_service()` return the services shared with adapters.
- `Simulator::shutdown()` aborts live games and signals engine threads to stop.

Both services share the same token signer and the same `GameTimeline` instance. Memory, SQLite, and Postgres modes all wire a store as timeline, `GameStore`, `MessageStore`, `MessageAudioStore`, and `ThoughtStore`; `Simulator::message_audio_store()` exposes the TTS clip cache so the web adapter can serve cached narration audio. Games are asynchronous controller-driven service state; there is no batch `run_game`.

Resume is exposed through `GameService::resume_game(game_id)` (wired to the MCP `resume_game` tool): with SQLite or Postgres persistence and an explicit signing secret, a restarted simulator restores a `Running` game from its persisted resolved setup and committed action log. Replay uses each action's recorded `SimulatorRevision`/policy profile (or the legacy cutoff schedule for unversioned logs). Pre-fix `Aborted` games whose error is an engine `ResponseError` and whose trailing action is unversioned are recovered by dropping that rejected action and trimming post-abort journal entries before replay.

## Modules

| Module      | Contents                                                          |
| ----------- | ----------------------------------------------------------------- |
| `simulator` | `SimulatorConfig`, `StoreConfig`, `Simulator` facade and builders |
| `error`     | `SimulatorError` wrapping core and MTG errors                     |

## Testing

```bash
cargo test -p agent-knights-simulator
cargo fmt --all --check
```
