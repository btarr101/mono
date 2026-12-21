# agent-knights-producer

> Producer facade for Agent Knights.

Orchestrates recording-only production stages. The POC branch keeps the manga route stages as modules in this crate before splitting them into stage crates.

## Boundaries

- Consumes artifacts/recordings only; never reads simulator runtime state and never talks to Blender directly.
- Emits versioned artifacts defined in `agent-knights-artifacts`.
- QA runs as a deterministic gate over the generated artifacts, not over live game state.

## Modules (POC manga route)

- `canon/` — deterministic ingest of a recorded legacy game archive into a `CanonLedger`: Table Cut by default, `directors_cut` opt-in adds private thoughts and hidden-draw facts with `private_commentary` channel attribution. Also derives and attaches a per-beat board-state snapshot (non-land permanents/tokens tracked from `EnterBattlefield`/`Sacrifice`/`Destroy`/`ObjectLeavesGame` events).
- `story/` — deterministic rule-based treatment and manga script builders over the canon ledger, behind the `TextModel` port (`DeterministicTextModel` default, `FixtureTextModel` for tests). Targets up to 4× `page_budget` beats (all 58 on the target game) and emits a `Board:` narration line per panel. Reader-facing copy strips export-only parentheticals and unrenderable emoji pictographs, and each message quote appears at most once across the script even when adjacent beats share message windows.
- `storyboard/` — deterministic panel-to-page packing and frame layout with dense 5–9 panel grid templates and smaller panels (larger page margins/gutters), one final splash.
- `qa/` — continuity, privacy, grounding, and storyboard checks producing a `QaReport`.
- `pipeline/` — `run_manga_stages` composes canon → treatment → script → optional storyboard → QA; `write_stage_artifacts` writes pretty JSON + markdown into the run directory.

`run_manga_stages` and `write_stage_artifacts` do not fail on QA failure: the report rides along in `MangaStageOutput::qa` so artifacts remain inspectable, and the CLI decides the exit status.

## Generated artifacts

`write_stage_artifacts` writes into `out_dir`:

- `canon.json`, `canon.md`
- `treatment.json`, `treatment.md`
- `script.json`, `script.md`
- `storyboard.json` (when the storyboard is built)
- `qa-report.json`
- `run.json` (cut, page budget, flags, beats/selected-beats/panels/pages counts, QA pass flag)

## Status

POC manga story pipeline implemented and fixture-tested against `docs/history/game-warlord-broker-sentinel-instigator/`. Produces the organized story artifacts (canon, treatment, script, storyboard) for handoff to an external image tool; image generation and comic rendering are out of scope. See `docs/history/manga-production-pipeline.md` for the POC scope and the planned crate split.

## Tests

```bash
cargo test -p agent-knights-producer
```
