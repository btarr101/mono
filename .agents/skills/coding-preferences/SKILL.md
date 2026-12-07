---
name: coding-preferences
description: Use when writing or reviewing code in this user's projects. Encodes personal preferences for explicit domain-qualified names, file layout with the primary type first, Strum-derived variant enums, exhaustive top-level matches, variant-owned behavior and UI, preserving per-variant state, generic iterator inputs, presentation-agnostic domain errors, small named helpers for repeated state transitions, pooled transient vectors, and tests focused on behavior over wiring.
---

# Coding Preferences

## Prefer explicit names

- Name types and functions for the domain they act on, not just their shape. `RoomEditorPaintKind` is clearer than `PaintKind`; `RoomEditorIntent` is clearer than `Intent`.
- Keep the concrete domain noun: `WorldDataEditorModal`, not `WorldEditorModal`; the editor edits world _data_, not the world itself. Do not shorten an established domain name for brevity.
- Don't overload a variant or a type to mean an unrelated action. If deletion isn't navigation, give the response a separate `deleted_current_asset` outcome instead of adding `DeletedCurrentAsset` to `NavRequest` (or overloading `Open(None)`).
- Qualify action/result/outcome types with the component that owns them: `DeleteRoomModalAction`, not `DeleteRoomAction`; `NewRoomModalAction`, not `NewRoomAction`. A bare `XAction` doesn't say whether it acts on X or is produced by X.
- Keep parallel types qualified consistently (`NewRoomModalAction` / `DeleteRoomModalAction`), even when only one was flagged.
- Avoid bare suffixes like `Kind`, `Type`, `Data`, `Info`, `Manager`, `Helper`, or `Config` without a domain qualifier.
- If a reviewer has to ask "what does this apply to?", the name is too vague; rename it.
- Short local names are fine when the type and scope make them obvious (`brush`, `cell`, `ui`). The rule targets type-level and cross-module names that readers encounter away from their definition.

## Prefer `_` for unused inputs

- If a closure or pattern input is not used, bind it as `_`: `map(|_| ...)`, not `map(|()| ...)` or `map(|value| ...)`.
- Use `_name` only when the value is intentionally unused but the name documents why (e.g. `_engine`).

## File and module layout

- Split cohesive concepts into separate files. The file tree should communicate the structure.
- Use `mod.rs` for module roots that own child modules: prefer `foo/mod.rs` with `foo/bar.rs` over `foo.rs` with `foo/bar.rs`.
- In a file with one primary type (usually the type named after the file/module, or the type owning the file's state), put that type at the top. Supporting types (intents, actions, payloads, forms) follow.
- Put impl blocks after the type declarations; keep helpers close to the type they serve.

## Prefer one top-level match per behavior

When a type has variants, dispatch with a single exhaustive `match` at the top level of the function. Do not scatter `if let` or `matches!` checks to decide what a variant does.

- Include no-op variants explicitly. `Brush::Chasm | Brush::Ground | Brush::Wall => {}` is better than omitting them, because it proves the case was considered.
- Adding a variant should be a compile error in every behavior that needs updating. Exhaustive matching is the extension mechanism.
- Keep variant order consistent across all matches for the type (`label`, `paint`, `delete`, `settings`, ...). This makes the matches easy to compare.
- Use `matches!` only for a boolean predicate in a guard or test, not for behavior dispatch.

```rust
// Preferred
pub fn delete(self, cell: &mut RoomDataCell) {
    match self {
        Brush::Chasm | Brush::Ground | Brush::Wall => {}
        Brush::Box { .. } => {
            if let Some(RoomDataAboveGroundObject::Box { .. }) = cell.above_ground_object() {
                cell.set_above_ground_object(None);
            }
        }
    }
}
```

```rust
// Avoid for dispatch
pub fn delete(self, cell: &mut RoomDataCell) {
    if matches!(self, Brush::Box { .. })
        && matches!(cell.above_ground_object(), Some(RoomDataAboveGroundObject::Box { .. }))
    {
        cell.set_above_ground_object(None);
    }
}
```

## Prefer closed enums over traits

- A small, closed set of variants is an enum. The compiler-enforced exhaustive matches are the point.
- Reserve trait objects for genuinely open or plugin-like sets. Do not introduce a trait just so each variant can have its own UI or behavior.
- Put variant-specific UI in a method on the enum with a top-level match, for example `Brush::settings(&mut self, ui)`. That keeps the UI next to the variant without losing exhaustiveness.
- If a variant owns settings, keep them in the variant payload or in a container with one instance per variant. Do not extract a payload in a caller just to reconstruct the variant.

```rust
impl Brush {
    pub fn settings(&mut self, ui: &mut egui::Ui) {
        match self {
            Brush::Chasm | Brush::Ground | Brush::Wall => {
                ui.weak("No settings for this brush");
            }
            Brush::Box { blob_id } => {
                ui.add(egui::DragValue::new(blob_id).range(0..=64));
            }
        }
    }
}
```

## Test behavior, not wiring

- Do not add unit tests for one-line delegation, trivial getters/setters, or enum wrappers that just forward to an existing method. The test restates the implementation without protecting real behavior.
- Prefer tests where logic branches, state survives across operations, parsing/validation happens, or a regression would be silent.
- A few focused tests beat a suite that mirrors every method.
- Leave data-only modules untested unless there is actual behavior to pin down. If a test only proves that `x.set_y()` calls `set_y`, delete it.

## Derive variant enums with Strum

- Do not hand-write a parallel `FooKind`, `FooType`, or `FooVariant` enum. Derive `strum_macros::EnumDiscriminants` on the data-carrying enum and use the generated `FooDiscriminants`.
- The generated enum mirrors the variants automatically, derives `Clone, Copy, Debug, PartialEq, Eq`, and propagates `#[default]` / `Default`.
- Use `strum::IntoDiscriminant` (`value.discriminant()`) or the generated `From`/`Into` instead of maintaining a manual `kind()` match.
- Use `#[strum_discriminants(name(...), vis(...), derive(...))]` only when a convention genuinely requires a different name or visibility.

## Preserve per-variant state

Switching between variants must not silently reset another variant's settings. Store one instance per variant (for example `Brushes([Brush; 4])` with `get(kind)` / `get_mut(kind)`), or keep the payload alive while the selection changes.

## Match the data shape to the actual cardinality

- If a function produces at most one item, return `Option<T>`, not `Vec<T>` or `PoolVec<T>` "for the future".
- If it consumes a sequence, accept `impl IntoIterator` (see below).
- Introduce a collection only when multiple items are real and a consumer needs them. Speculative collections add allocation, conversion, and ownership questions before they earn their keep.

## Accept generic iteration, not concrete collections

When a function only iterates its input, accept `impl IntoIterator` (or `impl Iterator`) rather than a concrete `Vec`, `PoolVec`, slice, or `&Vec`.

- This lets callers pass arrays, slices, vecs, pooled vectors, or lazy iterators without allocating or converting.
- When the function only reads the items, use `Item = &'a T` and call it with `collection.iter()`. This also keeps a `PoolVec` alive for the duration of the call so its buffer can return to the pool afterward.
- Do not force callers to hand over ownership just to iterate, and do not accept `&Vec<T>` where `impl IntoIterator<Item = &T>` or `&[T]` would do.

```rust
// Preferred
fn update<'a>(&mut self, intents: impl IntoIterator<Item = &'a Intent>) {
    for intent in intents {
        // ...
    }
}

update(intents.iter());

// Avoid
fn update(&mut self, intents: PoolVec<Intent>) {
    for intent in intents.iter() {
        // ...
    }
}
```

## Keep presentation out of domain errors

- Domain and validation errors should state what is wrong, not how it will be labeled in the UI. Return `"must end with .toml"`, not `"Path: must end with .toml"`.
- Add field labels, prefixes, colors, and wrapping at the view/display site, where the surrounding UI provides the context.
- Do not make error strings depend on a specific widget layout or label.

## Encapsulate repeated state transitions

- If the same take/match/put-back sequence appears at multiple call sites, add a small named helper or extension method and use it everywhere. The call site should say what it wants (`state.take_finished_ok()`), not restate the mechanics.
- Document what the helper consumes, what it leaves in place, and what it returns. For example, `take_finished_ok` extracts `Finished(Ok(_))` but leaves `Loading` and `Finished(Err(_))` intact for the spinner/error UI.

## Use `vecpool` for transient vectors

For per-frame or per-phase scratch vectors, prefer the workspace's `vecpool` crate over `Vec::new()` or `vec![]`:

- `vecpool::get()` for an empty scratch buffer.
- `vecpool::with_capacity(n)` when a size is known up front.
- `PoolVec<T>` in structs/enums that own a transient buffer.

Let the `PoolVec` drop at the end of the phase so its allocation returns to the thread-local pool. Avoid `.into_vec()` or consuming iteration when the buffer should be recycled.

## Separate view state from document state

For UI work, keep the two-phase split:

- A `view`/draw phase takes `&Document`, may mutate editor/session state, and emits intents.
- An `update`/apply phase takes `&mut Document`, applies intents, and starts or polls effects.

Do not mutate the document or start asset-store effects while drawing.
