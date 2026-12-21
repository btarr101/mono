# agent-knights-producer

> Producer facade for Agent Knights.

Orchestrates recording-only production stages. The POC branch keeps the manga route stages as modules in this crate before splitting them into stage crates.

## Boundaries

- Consumes artifacts/recordings only; never reads simulator runtime state and never talks to Blender directly.
- Emits versioned artifacts defined in `agent-knights-artifacts`.
- QA runs as a deterministic gate over the generated artifacts, not over live game state.

## Modules (POC manga route)

- `canon` — deterministic ingest of a recorded legacy game archive into a `CanonLedger`: Table Cut by default, `directors_cut` opt-in adds private thoughts and hidden-draw facts with `private_commentary` channel attribution.
- `story` — deterministic rule-based treatment and manga script builders over the canon ledger, behind the `TextModel` port (`DeterministicTextModel` default, `FixtureTextModel` for tests).
- `storyboard` — deterministic panel-to-page packing and frame layout.
- `cards` — resolves actual Magic card art references for canon cards from the local Scryfall oracle catalog, preferring in-universe printings via online Scryfall `-is:ub` queries with local fallback (`CardArtReference` in `ArtBible`).
- `art` — art bible and per-panel prompt compilation (visual-only prompts; no dialogue or lettering text; actual card art reference metadata/URIs included).
- `qa` — continuity, privacy, grounding, storyboard, and prompt checks producing a `QaReport`.
- `pipeline` — `run_manga_stages` composes canon → treatment → script → optional storyboard/art → QA; `write_stage_artifacts` writes pretty JSON + markdown into the run directory.

`run_manga_stages` and `write_stage_artifacts` do not fail on QA failure: the report rides along in `MangaStageOutput::qa` so artifacts remain inspectable, and the CLI decides the exit status.

## Generated artifacts

`write_stage_artifacts` writes into `out_dir`:

- `canon.json`, `canon.md`
- `treatment.json`, `treatment.md`
- `script.json`, `script.md`
- `storyboard.json` (when storyboard is built)
- `art-bible.json` (includes `card_references`), `prompts.json` (when art is built)
- `qa-report.json`
- `run.json` (cut, page budget, flags, beats/selected-beats/panels/pages counts, QA pass flag)

## Status

POC manga pipeline implemented and fixture-tested against `docs/history/game-warlord-broker-sentinel-instigator/`. See `docs/history/manga-production-pipeline.md` for the POC scope and the planned crate split.

## Tests

```bash
cargo test -p agent-knights-producer
```
