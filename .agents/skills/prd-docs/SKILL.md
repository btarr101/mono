---
name: prd-docs
description: Use when creating, moving, or organizing markdown design notes, plans, proposals, or mini PRDs. These are historical working artifacts, not official documentation; store them under the owning package/lib/module's `docs/history/` directory.
---

# Mini PRDs / Design History Docs

Markdown notes we create while designing or planning (mini PRDs, fix plans, proposals, review
notes, architecture drafts) are **not official documentation**. Keep them, but treat them as
point-in-time historical artifacts.

## Where they go

Put them under the `docs/history/` directory of the nearest owning scope:

- Repo/PR-wide notes: `<repo>/docs/history/`
  - e.g. `private/docs/history/PR-31-fix-plan.md`
- Crate/app/package notes: `<package>/docs/history/`
  - e.g. `private/apps/grappl/docs/history/data-driven-entities.md`
- Nested module notes: `<module>/docs/history/`
  - e.g. `private/libs/clockwork/src/graphics/text/docs/history/CURVATURE_TEXT_DESIGN.md`

Use the existing `history` spelling in this repo (not `historical`).

## Rules

- Don't leave mini PRDs in a module/package `docs/` root or next to official docs — move them to
  `docs/history/`.
- Don't treat them as official documentation: official docs (`README.md`, `ARCHITECTURE.md`, etc.)
  describe the current contract and live next to the code/module they document.
- If a design note produces durable decisions that become part of the long-term contract,
  summarize those decisions in the official docs/code comments separately; keep the mini PRD as
  history.
- Pick the narrowest owning scope; only use the repo-level `docs/history/` for cross-cutting or
  repo-wide items.
