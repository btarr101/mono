# agent-knights-renderer

> Renderer facade for Agent Knights.

Executes animation timelines and produces video through the Blender and FFmpeg backends.

## Boundaries

- Depends on `agent-knights-artifacts` and backend crates.
- Consumes timeline/audio artifacts only; contains no story or editorial logic.
- Blender/FFmpeg stay behind this facade.

## Status

Placeholder crate; implementation lands in milestone P12. See `docs/history/agent-knights-implementation-plan.md`.
