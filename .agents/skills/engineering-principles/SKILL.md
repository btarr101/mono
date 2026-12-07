---
name: engineering-principles
description: Guides implementation toward simple, elegant, maintainable software. Use for any code change or review, especially when deciding whether to add abstractions, configuration, state, or dependencies.
---

# Engineering Principles

The primary objective is simple, elegant, maintainable software. Correctness is necessary but not sufficient.

## Design Philosophy

1. Prefer simplicity over generality.
2. Prefer composition over unnecessary abstraction.
3. Avoid introducing concepts that aren't justified by actual requirements.
4. Prefer extending existing patterns over introducing new ones.
5. Minimize indirection. A developer should be able to follow the flow of execution naturally.
6. Avoid unnecessary state, configuration, and boilerplate.
7. Prefer removing complexity over adding abstractions to manage it.
8. Prefer the active theme and framework default styles over hardcoded numbers, sizes, and colors.

## Implementation Guidelines

- Understand the existing architecture before making changes.
- Keep changes focused on the requested functionality.
- Avoid unrelated refactoring.
- Don't introduce dependencies without a compelling reason.
- Don't duplicate existing functionality.
- Prefer small, cohesive interfaces.
- If a helper is only used by the methods of one type, make it an associated (static) function on that type rather than a free function.
- Don't preserve code merely because it already exists.
- For UI, defer to the framework's styles: use `ui.visuals()`, `ui.spacing()`, and `ui.style()` for colors, spacing, and sizing rather than hardcoded literals. Hardcoded values don't scale with the theme and drift into inconsistency.

## Before Completing a Task

Evaluate the implementation and fix what falls short:

- Is this the simplest reasonable solution?
- Did we introduce unnecessary abstractions?
- Can any code be eliminated?
- Does the implementation fit naturally into the existing architecture?
- Would another experienced developer find this pleasant to maintain?

Passing tests is a requirement, not the definition of completion.
