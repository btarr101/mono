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
- `cards/` — resolves actual Magic card art references for canon cards from the local Scryfall oracle catalog, preferring in-universe printings via online Scryfall `-is:ub` queries with local or name-based fallback (`CardArtReference` in `ArtBible`). Missing/malformed catalogs are errors rather than silent zero-ref runs.
- `art/` — art bible and per-panel prompt compilation (visual-only prompts; no dialogue or lettering text; typed `PanelReference`s with actual card art metadata/URIs). Panel prompts stage the Commander card game as an in-world magical battle (battle-mages, manifested spells/creatures, arcane card cues).
- `artgen/` — model-backed reference sheets and textless panel plates: `prompts.rs` composes visual-only prompts (strictly monochrome, card game staged as a magical battle), `cache.rs` handles prompt-hash manifests, `parallel.rs` runs order-preserving concurrent requests, `monochrome.rs` deterministically converts any color drift to grayscale (generated sheets/panels and copied card art; cached files healed in place). Requests 2K model outputs. Writes `art-references.json`, `panel-images.json`, and `art/{references,panels}/` itself before returning.
- `qa/` — continuity, privacy, grounding, storyboard, and prompt checks producing a `QaReport`.
- `pipeline/` — `run_manga_stages` composes canon → treatment → script → optional storyboard/art → QA; `generate_model_art_stage` runs the Google image stage over built prompts; `write_stage_artifacts` writes pretty JSON + markdown into the run directory.
- `backends/` — external image-provider adapters. `backends::google_image` calls the Google Generative Language `generateContent` REST endpoint directly (default model `gemini-3.1-flash-image`, 2K) with `GOOGLE_GEMINI_API_KEY` from an explicit `--env-file`, the environment, the app `.env` (`public/apps/agent-knights/.env`), or a `.env` in cwd ancestors up to the git root; the key is sent in the `x-goog-api-key` header. Scryfall card metadata HTTP lives in `cards/`, and card-art downloads live in `artgen/`.

`run_manga_stages` and `write_stage_artifacts` do not fail on QA failure: the report rides along in `MangaStageOutput::qa` so artifacts remain inspectable, and the CLI decides the exit status.

## Generated artifacts

`write_stage_artifacts` writes into `out_dir`:

- `canon.json`, `canon.md`
- `treatment.json`, `treatment.md`
- `script.json`, `script.md`
- `storyboard.json` (when storyboard is built)
- `art-bible.json` (includes `card_references`), `prompts.json` (when art is built)
- `art-references.json` — style/character generated reference sheets plus copied in-universe card art (`ReferenceKind::Card`)
- `panel-images.json` — per-panel plate paths, prompt hashes, seeds, reference IDs, model, backend
- `art/references/`, `art/panels/` — generated/saved image files (JPEG/PNG)
- `qa-report.json`
- `run.json` (cut, page budget, flags, beats/selected-beats/panels/pages counts, QA pass flag)

## Status

POC manga pipeline implemented and fixture-tested against `docs/history/game-warlord-broker-sentinel-instigator/`. Image generation defaults to Google `gemini-3.1-flash-image` and requires `GOOGLE_GEMINI_API_KEY`; `--image-provider mock` keeps the deterministic vector preview. See `docs/history/manga-production-pipeline.md` for the POC scope and the planned crate split.

## Tests

```bash
cargo test -p agent-knights-producer
```
