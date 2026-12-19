---
name: avoid-state-sync
description: Use when you catch yourself writing sync functions, cache functions, revision/version counters, dirty flags, invalidation callbacks, or mirrored copies of state to keep two places aligned. Treat those as symptoms of duplicated ownership and fix the model/flow design instead of adding synchronization or cache code.
---

# Avoid Syncing State

If you find yourself writing `sync_*`, `rebuild_cache`, `refresh_*`, `invalidate_*`,
`*_revision`, `*_version`, dirty flags, or a mirror of another value just to keep two places
aligned, stop. That is a symptom of duplicated ownership and a fundamental design problem.
Don't add synchronization code to paper over it.

## Fix the ownership, not the sync

1. Find the two sources of truth and decide who owns the data.
2. Eliminate the duplicate:
   - Read/borrow the owner directly instead of copying into a second field or buffer.
   - If a consumer needs data, put it on the model where it's owned rather than
     reconstructing it from an unrelated representation (for example, store a path on the
     prefab instead of rebuilding it from a handle's display label).
   - If UI needs mutable access (e.g. an immediate-mode text edit), bind/move the model
     value directly instead of mirroring it into a synced edit buffer. Moving a value out
     for one frame and putting it back (`take`/replace) is cheaper and clearer than a
     persistent mirror.
   - Let one `Loadable`/state machine own a lifecycle. Derive the view from its variants;
     don't keep parallel `fallback_paths`, `loading`, `error`, or cached copies of it.
3. Put transitions on the owning type (`state.poll()`, `state.try_apply()`). Call sites
   should request the transition, not recalculate or re-sync derived state.
4. Allocate/derive on the owner's change events, not in a function that takes another
   snapshot and tries to reconcile it every frame.

## Red flags

- A `sync` method whose only job is copying/looking up data from another state.
- A cache function plus fallback copy for values already returned by a `Loadable`.
- Version/revision counters, dirty flags, or invalidation lists used to keep two stores in
  sync.
- Reconstructing a value from a display string because the real value wasn't stored.
- Two structs mirroring the same field, or a view buffer that must be refreshed whenever
  the model changes.

## When a cache is actually justified

Crossing a real boundary with no shared ownership (e.g. an async external store listing or
a framework's own retained state) can justify a cache. Even then, one component must own
it, update it at the source's own event, and expose it without asking callers to sync it.
Prefer removing the duplicate ownership entirely first.
