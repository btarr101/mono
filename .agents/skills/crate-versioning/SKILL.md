---
name: crate-versioning
description: Use whenever changing code in a workspace crate. Requires manually bumping that crate's version in its Cargo.toml and refreshing Cargo.lock so releases and downstream consumers don't silently drift.
---

# Crate Versioning

Crates in this workspace version independently. There is no automatic version bump: when a
crate's code changes, its `Cargo.toml` version must change in the same piece of work.

## Rules

1. **Bump every crate whose code you changed.** Not just the top-level application.
2. **Do not bump crates you did not change.** A version bump implies a release.
3. **Use the smallest SemVer bump that matches the change:**
    - Patch: internal fixes, performance, refactors, tests, docs with no public API or behavior change.
    - Minor: any new, removed, or changed public API, or a behavior change. For `0.x` crates, breaking changes are also a minor bump (there is no stable API yet).
    - Major: only once the crate is at `1.0.0` or above.
4. **Transitive changes count.** If a library change requires a dependent crate's code to change,
   bump both. If only a dependency's version requirement needs updating, update that too.
5. **Refresh the lockfile.** Run `cargo check` (or `cargo build`/`cargo test`) after the bump so
   the lockfile records the new versions.
6. **Ignore generated changelogs.** Changelog files are produced by the release tooling. Do not
   hand-edit them unless explicitly asked.
7. **Path dependencies** do not need version edits. Only edit dependency versions if the
   dependency is declared with an actual version requirement.

## Checklist

Before finishing any crate change:

- [ ] Every modified crate's `Cargo.toml` has a bumped `version`.
- [ ] Unmodified crates are untouched.
- [ ] The lockfile is updated via a cargo command.
- [ ] The bump is in the same change/commit as the code change.
