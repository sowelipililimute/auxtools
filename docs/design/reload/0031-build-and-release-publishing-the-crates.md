# Publishing `auxtools` and `auxtools-impl` to crates.io

Only `auxtools` and `auxtools-impl` are published to crates.io. Every other workspace crate sets
`publish = false`, and installing the CLI from crates.io is not offered. Both crates share the
workspace version and are published together from the release workflow using crates.io trusted
publishing.

## Versions, package contents, and docs.rs

Users do not depend on `auxtools-impl` directly: its procedural macros are re-exported by
`auxtools`, and their expansions name `auxtools::...` paths that work only through `auxtools`.

Both crates share the workspace version (`version.workspace = true`). `auxtools/Cargo.toml` pins
`auxtools-impl` to the exact same version (`=VERSION`) because macro expansions can reference
`auxtools` items that change between releases, and `ci/set-version.py` (`AUXTOOLS_TOML`) updates
that requirement alongside the workspace version so the two never drift.

Each crate's `Cargo.toml` uses `include` to limit the package to what the build needs.
`auxtools/LICENSE` and `auxtools-impl/LICENSE` are symbolic links to the repository's `LICENSE`,
because Cargo packages only files inside the crate's directory and follows symlinks when packing the
archive.

`[package.metadata.docs.rs]` in `auxtools/Cargo.toml` builds documentation for both 32-bit targets.
Because docs.rs runs build scripts, has no MSVC toolchain for the Windows target, and links no
native code during rustdoc builds, `auxtools/build.rs` skips compiling C++ and assembly whenever
`DOCS_RS` is set.

`cargo publish` verifies each package by compiling it. `auxtools` must be verified against
`i686-unknown-linux-gnu` because its build script assembles 32-bit code that cannot build for a
64-bit host. The `crates` job in `.github/workflows/ci.yml` checks packaging and the docs.rs build
on pull requests.

## Publishing from the release workflow

"Publish crates to crates.io" is the last step of the Publish job in
`.github/workflows/release.yml`, after the extension is published to the Visual Studio Marketplace
and Open VSX. It is the newest step, and if it fails the tag, `master`, and the GitHub release are
already out. Running it last keeps a failure there from stopping the extension, and a rerun of the
job publishes only what is missing, because every step skips what is already done (including crate
versions already on crates.io).

The step publishes `auxtools-impl` and then `auxtools` from a git worktree of the `vVERSION` tag
rather than the job's own checkout, because that checkout is `master` from before the release
commit. It uses crates.io trusted publishing with no stored token, obtaining a short-lived token
that is revoked when the step ends, and does so with `curl` and `jq` instead of
`rust-lang/crates-io-auth-action` to avoid adding a third-party action. External trusted publisher
setup is recorded in
[Release workflow setup, checks, and step order](0021-build-and-release-the-release-workflow.md),
and the job's pinned Rust toolchain is covered in
[Rust toolchains, formatting, and minimum Rust versions](0022-build-and-release-rust-toolchains-and-formatting.md).

On a prerelease, the step rewrites the version in the worktree to `VERSION-pre` right before
publishing (with `--allow-dirty`), while the tag, release commit, and VS Code extension keep the
plain `MAJOR.MINOR.PATCH` version. No prerelease counter is needed on the suffix, because the Visual
Studio Marketplace refuses to publish a version twice and therefore every release advances to a
newer `MAJOR.MINOR.PATCH` version.

## Applies to

- `auxtools/Cargo.toml`: `include`, `[package.metadata.docs.rs]`, `auxtools-impl` requirement
- `auxtools-impl/Cargo.toml`: `include`, `version`
- `auxtools/build.rs`: `DOCS_RS`
- `ci/set-version.py`: `AUXTOOLS_TOML`
- `.github/workflows/release.yml`: "Publish crates to crates.io" step
- `.github/workflows/ci.yml`: `crates` job
