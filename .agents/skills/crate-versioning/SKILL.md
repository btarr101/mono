---
name: crate-versioning
description: Use when bumping a crate's version on a branch. Version bumps are relative to main and set once per branch, not at every change. Bump an edited crate's version a single time relative to main's version, then leave it alone until the PR merges.
---

# Crate Versioning

Crates in this workspace version independently. A branch carries **one** version bump relative to
`main` — decided once — and that bump stays put across subsequent commits. Do not re-bump on every
change.

## Rules

1. **One bump per branch, relative to main.** When you first change a crate on a branch, bump its
   `version` once from main's version using the smallest SemVer bump that fits the overall change
   (patch for internal fixes/refactors, minor for any public API or behavior change; for `0.x`
   crates breaking changes are also a minor bump).
2. **Do not keep bumping.** Later commits on the same branch must not increment the version again.
   If the version is already bumped relative to main, leave it.
3. **Do not bump crates you did not change.** A version bump implies a release.
4. **Refresh the lockfile** (`cargo check`/`build`/`test`) so `Cargo.lock` records the bumped
   versions. Only touch `Cargo.lock` for this version bump, not for re-resolving unrelated deps.
5. **Ignore generated changelogs.** Changelog files are produced by the release tooling. Do not
   hand-edit them unless explicitly asked.
6. **Path dependencies** do not need version edits. Only edit dependency versions if the dependency
   is declared with an actual version requirement.

## Checklist

- [ ] Each crate you changed is bumped exactly once, relative to its `main` version.
- [ ] No crate is bumped again by a later commit on the same branch.
- [ ] Unmodified crates are untouched.
- [ ] The lockfile records the bumped versions.
