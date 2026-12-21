# agent-knights-renderer

> Renderer facade for Agent Knights.

Executes animation timelines and produces video through the Blender and FFmpeg backends.

## Boundaries

- Depends on `agent-knights-artifacts` and backend crates.
- Consumes timeline/audio artifacts only; contains no story or editorial logic.
- Blender/FFmpeg stay behind this facade.

## Comic preview (POC)

`comic::render_preview(storyboard, script, prompts, art_bible, out_dir)` renders a deterministic, zero-dependency SVG/HTML preview of the storyboard. It is a **mock illustrated preview**, not a real image-model backend.

`comic::render_preview_with_plates(storyboard, script, prompts, art_bible, panel_images, art_root, out_dir)` composes model-generated panel plates from `PanelImages` (paths relative to `art_root`) into each clipped panel frame as base64 data URIs, keeps decorative borders, and overlays the same deterministic lettering/balloons/SFX; panels missing from `panel_images` fall back to the illustrated vector art. Embedded plates are why preview SVGs can grow to several MB per page. Its manifest backend is `model-panel-plates-svg-lettering` (vs `mock-illustrated-svg-preview`).

`comic::render_high_res_pages(page_paths, out_dir, width, height)` exports final raster PNG pages under `<out_dir>/final/` using `rsvg-convert` (override binary path with `AGENT_KNIGHTS_RSVG_CONVERT`); the CLI uses 3000×4200 (`HIGH_RES_PAGE_WIDTH`/`HIGH_RES_PAGE_HEIGHT`).

Lettering is static/expressive (no SMIL or CSS animation): grey burst backdrops under white stroked SFX glyphs, compact balloons, and full-width action/board-state caption strips at the panel top and bottom. Bubbles pack into the remaining space with a 2px clearance, a dense candidate grid, and font-shrink retries so boxes do not overlap; text is wrapped, shrunk, and truncated with an ellipsis as a last resort. SFX render underneath the white caption boxes so bursts never obscure caption text. Panel plates get a coarse edge-energy detail map (`DetailMap`); text boxes are placed in low-detail, character-anchor-avoiding spots instead of always stacking top-left. Pages are monochrome except player names in speaker tags, which are bold and colored per seat: generated plates are grayscale, copied card art is grayscale, lettering uses ink/white/grey, and the vector fallback panel art is desaturated with an SVG `monochrome` filter.

The vector fallback path:

- `pages/page-NN.svg` — one portrait SVG per storyboard page.
    - **Illustrated vector art**: screentone halftone backgrounds, setting-driven weather/table/arena/dungeon motifs, converging speed lines for `Climax`/`Splash` and action panels, energy swirls/sparks/spell orbs, ink splatters, impact flashes, and a vignette.
    - **Characters**: stylized manga figures for each `panel.characters` entry with deterministic per-seat palettes (seat 0 Warlord red/orange, seat 1 Broker gold/black, seat 2 Sentinel blue/white, seat 3 Instigator purple/green, plus fallbacks), expression-driven eyes/brows/mouth, and action-driven poses (cast, attack/swing, defend, stagger/collapse, point, sit/speak, flee).
    - **Dynamic panel framing**: slanted/cut-corner polygonal panels with thick ink borders and `<clipPath>` art clipping, varied deterministically per panel; lettering is placed inside an inner safe area so it is never clipped.
    - **Card art references**: `panel.cards_depicted` is matched against `art_bible.card_references` (case-insensitive, front face before `//`). Matched cards render as floating rotated Magic-card props using `image_uri_normal` (or `image_uri_art_crop` inside a styled frame) with an "IN-UNIVERSE · SET" tag when available; missing URIs and unmatched cards fall back to a styled vector card frame built from `color_identity`, name, mana cost, and type line.
    - **Expressive lettering**: static rotated SFX with white stroked italic glyphs, ink shadow, grey burst backdrop, and stacked multi-word segments (drawn under captions); rounded speech balloons with tails toward the speaker, jagged starburst balloons for shouted/ALL-CAPS lines, dashed cloud balloons with thought tails for inner monologue, and angular narration caption boxes with an ink accent bar. Action narration and board-state captions own full-width top/bottom strips; balloons shrink and retry placement until they find a non-overlapping slot. ALL-CAPS and `!`/`?` words inside narration and dialogue are emphasized with bolder italic accent `<tspan>` runs. Text is wrapped and preserved, with font shrinking and ellipsis truncation to fit.
    - **Page decor**: diagonal ink slashes, halftone corners, and a page number; CSS page-reveal/fade animation.
- `index.html` — gallery embedding each page SVG with fade-in and hover styling.
- `render-manifest.json` — `ak.render_manifest.v1` manifest (`backend: mock-illustrated-svg-preview`) with one `RenderedPanel` per script panel, carrying the page path and matching prompt hash/seed.

No image-model API or external fonts/images are required for the vector fallback; optional high-res PNG export shells out to `rsvg-convert`. Remote card `href`s are references only; rendering remains deterministic and identical inputs produce byte-identical output. Model image generation lives in the producer (`artgen` + `backends::google_image`), not here.

## Status

Comic preview module is implemented for the POC; animation timeline/video implementation lands in milestone P12. See `docs/history/agent-knights-implementation-plan.md`.
