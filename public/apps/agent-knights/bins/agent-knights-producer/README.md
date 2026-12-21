# agent-knights-producer (CLI)

> Standalone producer CLI for Agent Knights.

Package name is `agent-knights-producer-cli`; the executable target is `agent-knights-producer`. Thin composition root over the producer facade and the renderer's comic preview.

## Usage

```bash
cargo run -p agent-knights-producer-cli -- manga \
  --archive docs/history/game-warlord-broker-sentinel-instigator \
  --out /tmp/ak-manga-poc
```

### `manga` flags

- `--archive <dir>` — recorded game archive directory.
- `--out <dir>` — directory for generated artifacts (created if missing).
- `--directors-cut` — opt into private thoughts and hidden draws; default is Table Cut.
- `--page-budget <n>` — target page budget for the treatment (default `16`).
- `--storyboard` — build the storyboard page plan.
- `--art` — build the art bible and per-panel prompts (implies `--storyboard`).
- `--preview` — render the deterministic SVG/HTML comic preview into `<out>/preview` (implies `--storyboard` and `--art`).
- `--all` — run every stage and render the preview (implies `--storyboard`, `--art`, `--preview`).
- `--cards <path>` — local Scryfall oracle card catalog for actual Magic card art references (default `data/cards.json`).
- `--offline-card-refs` — skip online Scryfall printing lookup; use the local catalog only instead of preferring in-universe printings.

By default (no stage flags) the CLI stops after the script: it runs canon, treatment, script, and QA, writes those artifacts, and exits.

### Output

Stage artifacts are written into `--out`:

- `canon.json`, `canon.md`
- `treatment.json`, `treatment.md`
- `script.json`, `script.md`
- `storyboard.json` (with `--storyboard`, `--art`, `--preview`, or `--all`)
- `art-bible.json`, `prompts.json` (with `--art`, `--preview`, or `--all`)
- `qa-report.json`, `run.json`

With `--preview`/`--all`, the renderer adds `preview/pages/page-NN.svg`, `preview/index.html`, and `preview/render-manifest.json`. The preview uses dynamic multi-panel pages, illustrated vector characters/effects, actual in-universe Magic card art when available (online card image URLs), and expressive/animated lettering. Output is an ignored build artifact under `docs/history/game-*/manga-poc/` when generated there; do not commit it.

Artifacts are always written before the QA verdict is enforced. If QA fails, the CLI prints the failed check ids/messages to stderr and exits nonzero.

## Status

POC manga pipeline CLI implemented. Animation production commands land with milestone P11/P12; see `docs/history/manga-production-pipeline.md`.

## Build

```bash
cargo build -p agent-knights-producer-cli
```
