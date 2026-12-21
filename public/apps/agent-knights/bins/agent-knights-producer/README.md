# agent-knights-producer (CLI)

> Standalone producer CLI for Agent Knights.

Package name is `agent-knights-producer-cli`; the executable target is `agent-knights-producer`. Thin composition root over the producer facade and the renderer's comic preview.

## Usage

```bash
cargo run -p agent-knights-producer-cli -- manga \
  --archive docs/history/game-warlord-broker-sentinel-instigator \
  --out /tmp/ak-manga-poc
```

Image generation is on by default using the Google provider. Provide `GOOGLE_GEMINI_API_KEY` in the environment, in `public/apps/agent-knights/.env` (preferred over higher `.env` files), in an ancestor `.env` up to the git root, or via `--env-file`. Set `--image-provider mock` for the deterministic vector preview with no API calls.

### `manga` flags

- `--archive <dir>` — recorded game archive directory.
- `--out <dir>` — directory for generated artifacts (created if missing).
- `--directors-cut` — opt into private thoughts and hidden draws; default is Table Cut.
- `--page-budget <n>` — target page budget for the treatment (default `16`).
- `--storyboard` — build the storyboard page plan.
- `--art` — build the art bible and per-panel prompts (implies `--storyboard`).
- `--generate-art` — generate reference sheets and panel plates with the image provider without rendering a preview (implies `--storyboard` and `--art`).
- `--preview` — render the composed SVG/HTML preview (implies `--storyboard`, `--art`; with the default Google provider it also generates art/cache hits first).
- `--all` — run every stage, generate art, and render the preview (implies `--storyboard`, `--art`, `--generate-art`, `--preview`).
- `--image-provider <google|mock>` — image backend (default `google`; `mock` uses the deterministic vector preview and makes no image API calls).
- `--image-model <id>` — Google image model id (default `gemini-3.1-flash-image`, i.e. Nano Banana 2; requests 2K outputs).
- `--force-art` — regenerate reference sheets/panels even when cached images match prompt hashes.
- `--env-file <path>` — explicit `.env` file containing `GOOGLE_GEMINI_API_KEY` (wins over environment/repo `.env`).
- `--cards <path>` — local Scryfall oracle card catalog for actual Magic card art references (default: `data/cards.json` from cwd, else the app root; missing catalogs are errors).
- `--offline-card-refs` — skip online Scryfall printing lookup; use the local catalog only instead of preferring in-universe printings.

By default (no stage flags) the CLI stops after the script: it runs canon, treatment, script, and QA, writes those artifacts, and exits.

### Output

Stage artifacts are written into `--out`:

- `canon.json`, `canon.md`
- `treatment.json`, `treatment.md`
- `script.json`, `script.md`
- `storyboard.json` (with `--storyboard`, `--art`, `--preview`, or `--all`)
- `art-bible.json`, `prompts.json` (with `--art`, `--preview`, or `--all`)
- `art-references.json`, `panel-images.json` and `art/references/`, `art/panels/` (with Google art generation)
- `preview/pages/page-NN.svg`, `preview/index.html`, `preview/render-manifest.json` (with `--preview`/`--all` or Google `--generate-art --preview`; note `--all` includes preview)
- `preview/final/page-NN.png` — **final high-resolution raster pages at 3000×4200** (requires `rsvg-convert`/librsvg on PATH, or set `AGENT_KNIGHTS_RSVG_CONVERT`)
- `qa-report.json`, `run.json`

With the Google provider, 2K model outputs are forced to grayscale (including copied card art) and embedded as base64 data URIs inside each clipped panel frame, then overlaid with static expressive borders, compact balloons/narration, and SFX placed in low-detail areas of each plate. Pages are dense (up to 9 panels/page; target game = 58 detailed panels over 8 pages) and every panel carries a derived board-state caption. Everything is black-and-white except bold per-seat colored player names in speaker tags; literal card art in panels is monochrome. With `--image-provider mock`, preview pages use the monochrome-filtered vector fallback (including remote card image URLs). Output is an ignored build artifact under `docs/history/game-*/manga-poc/` when generated there; do not commit it.

Artifacts are always written before the QA verdict is enforced. If QA fails, the CLI prints the failed check ids/messages to stderr and exits nonzero.

## Status

POC manga pipeline CLI implemented. Animation production commands land with milestone P11/P12; see `docs/history/manga-production-pipeline.md`.

## Build

```bash
cargo build -p agent-knights-producer-cli
```
