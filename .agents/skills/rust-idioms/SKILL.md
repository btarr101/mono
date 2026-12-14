---
name: rust-idioms
description: Rust-specific idioms and workspace conventions that don't generalize. Use when writing or changing Rust code. Covers `mod.rs` module layout, plain `pub` visibility and preludes, exhaustive `match` (never `matches!`), Strum discriminants, `impl IntoIterator` signatures, and `vecpool`/`PoolVec`.
---

# Rust Idioms

Rust-only specifics. The language-agnostic rules live in `coding-preferences`.

## Module layout

- Use `mod.rs` for module roots that own child modules: prefer `foo/mod.rs` with `foo/bar.rs`
  over `foo.rs` with `foo/bar.rs`.

## Visibility and preludes

- Never write restricted visibility (`pub(super)`, `pub(crate)`, `pub(in path)`); use plain `pub`.
  Gate what leaves a module with the module's declaration visibility (`mod foo;` vs `pub mod foo;`)
  and deliberate re-exports.
- Don't require consumers to `use foo::prelude::*;`. Put the curated API in a `prelude` module and
  re-export it at the crate root so items can be named by path. Keep macro-support items out of the
  public surface with `#[doc(hidden)] pub mod __private`.

## Enums and matching

- Write one exhaustive `match` per behavior; include no-op arms explicitly; keep arm order
  consistent across matches for the same type.
- Never use the `matches!` macro. It erases which variants exist and silently keeps compiling when a
  new variant is added. Test a variant with an exhaustive `match`; if the check is repeated, extract
  a named predicate method on the type (`fn is_applying(&self) -> bool`) that uses an exhaustive
  `match`.
- Derive `strum_macros::EnumDiscriminants` for a parallel discriminant enum instead of hand-writing
  `FooKind`/`FooType`; use `strum::IntoDiscriminant` (`discriminant()`) rather than a manual `kind()`
  match.
- Keep per-variant settings in the variant payload or in one instance per variant (e.g.
  `Brushes([Brush; 4])` with `get`/`get_mut`).

## Signatures

- When a function only iterates its input, accept `impl IntoIterator` (or `impl Iterator`) rather
  than `Vec`, `PoolVec`, a slice, or `&Vec`.
- When only reading, use `Item = &'a T` and call it with `collection.iter()`; this also keeps a
  `PoolVec` alive for the call so its buffer can return to the pool afterward.
- Do not force callers to give up ownership just to iterate, and don't accept `&Vec<T>` where
  `impl IntoIterator<Item = &T>` or `&[T]` would do.
- If a helper is only used by one type's methods, make it an associated function on that type
  (`Type::helper(..)`) instead of a free function.

## Transient vectors

- Prefer the workspace `vecpool` crate over `Vec::new()`/`vec![]` for per-frame or per-phase
  scratch buffers: `vecpool::get()`, `vecpool::with_capacity(n)`, `PoolVec<T>` in structs/enums.
- Let the `PoolVec` drop at the end of the phase; avoid `.into_vec()` or consuming iteration when
  the buffer should be recycled.
