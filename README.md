# Mono

Monorepo for everything. The structure is as follows:

```
mono/
├── private  # Private subrepo
└── public   # Public projects
```

## Releasing

Crate versions are controlled by hand: bump the `version` in the relevant
`Cargo.toml` and merge. The release workflows use the vendored
`cargo-smart-release` to tag and release crates whose current version has no
corresponding tag yet.

### cargo-smart-release dependent promotion quirk

The release workflows pass every workspace crate to `cargo smart-release`.
smart-release promotes any requested crate that depends on a version-adjusted
crate for release, even if that dependent's own directory did not change. With
`--bump keep`, the promoted dependent keeps its current version, so if that
version is already tagged the release fails the existing-tag check.

When bumping a crate's version, also bump any workspace crates that depend on it.
For example, bumping a private library crate also requires bumping the private
app crates that depend on it.
