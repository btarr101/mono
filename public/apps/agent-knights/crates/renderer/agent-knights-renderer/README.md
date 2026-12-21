# agent-knights-renderer

> Renderer facade for Agent Knights.

Executes animation timelines and produces video through the Blender and FFmpeg backends.

## Boundaries

- Depends on `agent-knights-artifacts` and backend crates.
- Consumes timeline/audio artifacts only; contains no story or editorial logic.
- Blender/FFmpeg stay behind this facade.

## Comic preview (POC)

`comic::render_preview(storyboard, script, prompts, out_dir)` renders a deterministic, zero-dependency SVG/HTML preview of the storyboard using placeholder art:

- `pages/page-NN.svg` — one portrait SVG per storyboard page with panel frames, placeholder labels, and lettering (narration boxes, dialogue and inner-monologue balloons, SFX).
- `index.html` — simple gallery embedding each page SVG.
- `render-manifest.json` — `ak.render_manifest.v1` manifest (`backend: mock-svg-preview`) with one `RenderedPanel` per script panel, carrying the page path and matching prompt hash/seed.

No external image API or PNG generation; identical inputs produce byte-identical output.

## Status

Comic preview module is implemented for the POC; animation timeline/video implementation lands in milestone P12. See `docs/history/agent-knights-implementation-plan.md`.
