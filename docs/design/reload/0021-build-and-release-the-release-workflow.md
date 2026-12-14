# Release workflow setup, checks, and step order

`.github/workflows/release.yml` depends on repository, marketplace, and crates.io configuration
outside the repository:

- A `release` environment restricted to `master`.
- A Visual Studio Marketplace Trusted Publishing policy for publisher `sohpea`, scoped to repository
  `auxtools/auxtools`, workflow `release.yml`, and environment `release`.
- An Open VSX trusted publisher for extension `sohpea.auxtools` with the same repository, workflow,
  and environment.
- A crates.io trusted publisher for each of `auxtools` and `auxtools-impl` with the same repository,
  workflow, and environment.
- A deploy key with write access and permission to bypass the rulesets protecting `master` and `v*`
  tags, with its private key in the `release` environment's `RELEASE_DEPLOY_KEY` secret.

## Publishing and version updates

The VS Code Marketplace rejects versions with a prerelease suffix, so a release version must be
plain `MAJOR.MINOR.PATCH`. Leaving the workflow's `version` input blank takes `master`'s current
version without its `-dev` suffix (for example, `4.0.1-dev` gives `4.0.1`), and the same version
checks apply (plain `MAJOR.MINOR.PATCH`, not older than `master` or the latest release, and no
existing tag).

Checking the `prerelease` input keeps the plain version on the tag, release commit, and VS Code
extension, and marks the GitHub release as a prerelease (it is still created to carry the binaries).
For the Visual Studio Marketplace, CI packages the `.vsix` with
`editors/vscode/package.py --pre-release` to mark its manifest as a pre-release, because the
Marketplace accepts `vsce publish --pre-release` only for packages marked that way. Open VSX is
skipped, and the crates are published as `VERSION-pre` (see
[Publishing `auxtools` and `auxtools-impl` to crates.io](0031-build-and-release-publishing-the-crates.md)).
The next development commit still advances to the next patch version with `-dev`, because the Visual
Studio Marketplace never allows a version to be published twice.

The Publish job installs `vsce`, `ovsx`, the pinned Rust toolchain, and the 32-bit compilers before
pushing the tag and `master`, so an install failure stops the release before anything is pushed. It
pushes the tag and `master` atomically: if `master` moved since the run started, the push is
rejected, neither the tag nor `master` is pushed, and the release must be run again manually
(retrying Publish cannot succeed because its commits no longer fast-forward `master`). Otherwise,
Publish is safe to retry and skips what is already done (a pushed tag, an existing GitHub release,
an already published extension version, or crate versions that crates.io already has). Publishing to
crates.io runs last, after Open VSX, so a failure in the newest step does not stop the extension
from publishing (see
[Publishing `auxtools` and `auxtools-impl` to crates.io](0031-build-and-release-publishing-the-crates.md)).

`ci/set-version.py` relies on workspace packages having no `source` line in `Cargo.lock` to update
only workspace crates that inherit the workspace version, and edits `package.json` with a regular
expression instead of rewriting the JSON to keep its formatting.

## Applies to

- `.github/workflows/release.yml`
- `ci/set-version.py`
- `editors/vscode/package.py`: `--pre-release`
