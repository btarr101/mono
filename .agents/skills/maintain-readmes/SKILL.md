---
name: maintain-readmes
description: Use whenever you add, change, rename, or remove code, modules, crates, packages, apps, CLI flags, configuration, public APIs, behavior, tests, or build/run steps. Ensures every owned scope has an accurate, current README.md and that README updates land with the change instead of going stale.
---

# Maintain READMEs

READMEs are required, first-class documentation. Updating them is part of the change, not optional cleanup.

## Core rule

Every app, package, and crate has a `README.md` at its root. Whenever a change affects what that scope is, does, exposes, requires, or how you build/run/test it, update the owning README in the same change. If a scope has no README when you start working in it, create one.

This applies to changes to:

- apps, services, libraries, crates, and nested packages
- CLI commands, flags, binaries, and entry points
- public APIs, types, tools, schemas, and protocols
- behavior, invariants, permissions, auth, and visibility rules
- build/run/test commands, env vars, configuration, dependencies, and data paths
- directory layout, crate boundaries, and ownership responsibilities

## Where READMEs live

Use the nearest owning scope:

- app/service/package: `<scope>/README.md`
- crate: `<crate>/README.md`
- substantial nested module: `<module>/README.md` when it owns a contract or commands not fully covered by its parent

Keep temporary design notes, PRDs, and decision history under `docs/history/` (see the `prd-docs` skill). READMEs describe the current contract; history docs describe how we got here.

## What to include

Keep it short, accurate, and useful. Include the relevant subset of:

- purpose / responsibility in one or two sentences
- status when the scope is scaffolded or partially implemented
- quick start / build / test commands
- layout, key entry points, and module map
- public API or CLI usage
- configuration, env vars, and data paths
- boundaries and non-responsibilities (what must not depend on what)
- links to deeper docs or `docs/history/` notes

Do not copy code or duplicate exhaustive API docs; document the contract and point to source/tests. Prefer concise sections and runnable snippets.

## Workflow

1. Find the owning scope(s) for the change.
2. Read the existing README before editing.
3. Update sections affected by the change; remove stale claims and examples.
4. Add a README if the scope lacks one.
5. Verify commands, paths, names, links, and examples match the code.
6. In a PR, mention README updates in the summary when relevant.

## Checklist before finishing

- [ ] Touched scopes have READMEs
- [ ] Commands and paths work as written
- [ ] No stale behavior, flags, layout, or boundary claims
- [ ] Official contract lives in README; design history stays in `docs/history/`
