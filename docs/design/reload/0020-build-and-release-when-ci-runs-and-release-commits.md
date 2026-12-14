# When CI runs and how it handles releases

To avoid running the full build and test matrix on every push to a fork, `.github/workflows/ci.yml`
runs automatically only in repositories owned by `auxtools` (enforced by the jobs' `if` conditions).
Other repositories, including forks, must start it manually through `workflow_dispatch`. Native
Windows tests (`test-windows`) run on the latest BYOND build for ordinary CI runs and on all
representative builds during a release.

A release creates two commits: the release commit, which differs from the already linted and built
`master` only in version numbers, and the next "-dev" commit, which differs from the tested release
tree only in its version. Because of that, a release run skips `clippy`, `minimum-rust`, and
`crates`. The [release workflow](0021-build-and-release-the-release-workflow.md) passes the release
commits to `ci.yml` as the `release.bundle` artifact, and CI jobs check out the release tag from it,
because the commits are pushed only after CI passes (in the Publish job). Release jobs restore no
caches and no file timestamps.

Each cache key has a single writer: only `build-linux` and `build-windows` save the crate cache
(`actions/cache`), and only `build-windows` saves the Windows SDK cache. `clippy`, `minimum-rust`,
and `crates` only restore caches (`actions/cache/restore`).

## Applies to

- `.github/workflows/ci.yml`: `on:` triggers and job `if` conditions
- `.github/workflows/release.yml`: "Commit release and next development version" step
