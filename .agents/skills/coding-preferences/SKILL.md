---
name: coding-preferences
description: Language-agnostic coding preferences and engineering principles. Use for any code change or review in any language. Covers design philosophy, smallest targeted changes, functional-over-imperative and strict typing, naming, file/type layout, closed-union dispatch, making invalid states unrepresentable, API shape (cardinality, boolean returns/arguments, domain errors), call-site preconditions, state helpers, unidirectional UI (MVU/MVI), and tests.
---

# Coding Preferences

Language-agnostic. Applies to code in any language. Rust-specific idioms live in
`rust-idioms`.

## Design philosophy

1. Prefer simplicity over generality.
2. Prefer composition over unnecessary abstraction.
3. Avoid introducing concepts that aren't justified by actual requirements.
4. Prefer extending existing patterns over introducing new ones.
5. Minimize indirection. A reader should be able to follow the flow of execution naturally.
6. Avoid unnecessary state, configuration, and boilerplate.
7. Prefer removing complexity over adding abstractions to manage it.
8. Prefer the active theme and framework defaults over hardcoded numbers, sizes, and colors.
9. Prefer functional over imperative: expressions over statements, `map`/`filter`/`fold` over
   hand-written loops and mutation, pure helpers over shared mutable state.
10. Treat the type system as the primary correctness tool: prefer precise static types over
    `any`/dynamic, encode invariants in types (newtypes, enums, optionals) instead of comments or
    runtime checks, and let the compiler enforce constraints.
11. Express preconditions at the call site. If an operation only applies in some state, call it
    only in that state instead of relying on a no-op early return. A call should mean the work
    happened; don't make readers inspect a body to discover that a call does nothing. Keep internal
    guards for invariants, but don't use them to hide irrelevant calls.

## Small, targeted changes

- Implement the smallest change that solves exactly what was asked.
- Don't add extra APIs, optional features, validation, assertions, abstractions, or refactors
  unless requested.
- Reuse existing fields and dependencies before adding new parameters.
- Keep public signatures short and ergonomic.
- When several approaches are valid, choose the one with the fewest moving parts.
- Preserve behavior outside the requested scope.
- Keep explanations brief: apply the change, report the files touched and any validation run, and
  skip design discussion unless asked.

## Whitespace and rhythm

- Space code humanely: a blank line is a paragraph break in the function's prose. Use one between
  distinct phases (setup, validation, computation, branch, result) so the eye can chunk the
  function at a glance.
- Don't split things that belong together, and remove existing blank lines that do: a binding and
  the check/use immediately consuming it, a builder/setup and the loop or branch that fills it,
  consecutive steps of one action. Those are one thought.
- Format for the reader's rhythm, not symmetry. If a block feels like a cramped wall of text, break
  it where the thought changes; if a gap breaks a single thought in half, close it.

## Naming

- Name types and functions for the domain they act on, not just their shape. `RoomEditorPaintKind`
  is clearer than `PaintKind`; `WorldDataEditorModal`, not `WorldEditorModal`.
- Keep the concrete domain noun; don't shorten an established name for brevity.
- Don't reuse a name for an unrelated action; give it a distinct result/outcome instead of
  overloading an existing variant or type.
- Qualify outcome/action types with the component that owns them (`NewRoomModalAction`, not
  `NewRoomAction`), consistently across siblings.
- Avoid bare suffixes (`Kind`, `Type`, `Data`, `Info`, `Manager`, `Helper`, `Config`) without a
  domain qualifier.
- If a reviewer has to ask "what does this apply to?", the name is too vague; rename it.
- Name functions by their real action. A function that constructs or returns data builds it
  (`build_*`/`compute_*`/`make_*`) — it doesn't `display_*`/`draw_*` it. Rendering verbs imply
  rendering. `build_lines` for a function returning the lines, `draw_lines` only if it draws.
- Short local names are fine when the type and scope make them obvious (`brush`, `cell`, `ui`).
- Mark intentionally unused inputs explicitly (`_` in Rust; `_name` when the name documents why).

## File and type layout

- Split cohesive concepts into separate files; the file tree should communicate the structure.
- Nest modules by usage: if a child concept is only used by one module, make that module a
  directory/package and put the child inside it. If several siblings share it, keep it at their
  common parent.
- Put the primary type (the one the file/module is named for, or that owns the state) at the top;
  supporting types (intents, actions, payloads, forms) follow.
- Declarations before implementations; keep helpers close to the type they serve.

## Dispatch over closed sets

- Dispatch over a closed set of variants with one exhaustive match/switch at the top level of the
  behavior; don't scatter type checks across the function.
- Include no-op cases explicitly; adding a variant should be a compile error everywhere it matters.
- Keep variant order consistent across all dispatches for the same type.
- Don't collapse a set of variants into a boolean predicate that erases them (e.g. Rust's `matches!`).
  Prefer an exhaustive `match`, an `if let` for a genuinely single case, or a named predicate method
  on the type. A predicate call site hides which cases exist and keeps compiling when a variant is
  added.
- Prefer a closed enum/sealed union over an open polymorphism hierarchy for a small, fixed set.
- Preserve per-variant state: switching variants must not silently reset another variant's data.

## Make invalid states unrepresentable

- Prefer one closed enum/union whose variants carry the data for each legal state over several
  independent `Option`/`bool` fields that can disagree. A struct where two flags can both be true
  admits states the code never means to handle.
- Collapse mutually exclusive fields into a single state value: `Applying { job, source }` /
  `Failed { source, error }` / `Applied { source }` instead of separate `Option` fields for the job,
  source, error, and last result.
- Move data into the variant that owns it, so it can't be read in the wrong state and can't exist
  without the state that gives it meaning.
- Encode invariants in the type when cheap: non-empty collections for data that must not be empty,
  newtypes for validated values, optionals instead of sentinel values, enums/ranges instead of magic
  numbers.
- Don't add a nullish/empty variant (`None`, `Unchanged`, `Empty`, ...) to an enum when `Option`
  can carry that state; use `Option` instead. Nested `Option<Option<T>>` is fine when "no choice"
  and "explicitly cleared" both matter.
- If several fields must stay in sync, group them in a type that can only be constructed in a valid
  combination.
- Put transitions on the state type (`state.poll()`, `state.dismiss()`) so every legal transition is
  in one place and illegal ones aren't expressible.

## API shape

- Match the data shape to cardinality: for at most one result, return an optional, not a collection.
- A returned boolean must be self-describing; if the meaning isn't obvious from the name, return an
  output struct with a named field instead.
- Avoid boolean arguments. Pass the data the boolean would select, or use a named enum when the
  callee genuinely switches between two behaviors.
- Keep presentation out of domain errors: state what is wrong, not how it will be labeled; add
  labels, colors, and wrapping at the view/display site.
- Accept the most general abstraction for inputs you only traverse (an iterable/iterator) rather
  than a concrete container.
- When a function only reads a value, take a borrow (`&T`) rather than an owning handle or wrapper
  (`H<T>` / `&H<T>`). Don't make callers surrender a handle just to read from it.

## State transitions

- Encapsulate repeated state transitions in one named helper; call sites should say what they want
  (`state.take_finished_ok()`), not restate the mechanics.

## UI architecture: unidirectional data flow (MVU / MVI)

- Prefer Model–View–Update (The Elm Architecture) / Model–View–Intent — unidirectional data flow —
  for any UI we control.
- The view/draw phase reads state, may mutate view-local ephemeral session state (scroll, hover,
  selection), and emits intents. It must not mutate the document/model or start side effects.
- The update/apply phase consumes intents, mutates the document/model, and starts or polls effects.
- Keep a single source of truth for the document, and keep the flow one-directional
  (view → intent → update → model).
- When a framework dictates the paradigm (e.g. React's component/state model), follow that framework
  instead of forcing MVU.

## Hot paths and allocations

- Per-frame UI code and per-item loops are hot paths. Do not clone owned strings, paths, or
  collections there just to read, compare, or edit them.
- Borrow instead: `&str`, `&T`, slices, and iterators. Keep `&str`/`Option<&str>` in view
  state rather than allocating display copies.
- For editable text, keep a reusable buffer in editor state across frames and only copy it
  when an edit actually changes the model. Don't rebuild the buffer from the model every
  frame.
- Cache derived collections (filtered/sorted/deduplicated lists) and rebuild them when the
  source changes, not on every draw or update pass.
- Allocate on discrete events (selection changes, finished loads, user edits), not on every
  render/update tick.
- When ownership genuinely needs to be cloned or shared, prefer cheap handles or compact
  owned types (`Rc<str>`/`Arc<str>`, `Box<str>`, `Rc<[T]>`, handles) over deep-cloning
  `String`/`Vec`. Move values out with `std::mem::take` when the old value isn't needed.

## Tests

- Test behavior, not wiring. Don't test one-line delegation or trivial getters/setters.
- Prefer tests where logic branches, state survives across operations, or parsing/validation happens.
- A few focused tests beat a suite that mirrors every method. Leave data-only modules untested
  unless there is real behavior to pin down.

## Implementation guidelines

- Understand the existing architecture before making changes; keep changes focused; avoid unrelated
  refactoring.
- Don't introduce dependencies without a compelling reason; don't duplicate existing functionality.
- Prefer small, cohesive interfaces. If a helper is only used by the methods of one type, make it an
  associated (static) function on that type rather than a free function.
- Don't preserve code merely because it already exists.
- When the caller already knows a condition (a collection is non-empty, an error exists, a
  confirmation is pending), make the call conditional and pass the data that proves it. Don't
  re-read shared state inside the callee just to decide whether the call should have happened.
- For UI, defer to the framework's styles (`visuals()`/`spacing()`/`style()`) rather than hardcoded
  literals.

## Before completing a task

- Is this the simplest reasonable solution? Did we introduce unnecessary abstractions? Can any code
  be eliminated? Does it fit naturally into the existing architecture? Would another experienced
  developer find it pleasant to maintain?
- Passing tests is a requirement, not the definition of completion.
