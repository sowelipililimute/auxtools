# Locating the launcher binary when Cargo's path is gone

Cargo passes the launcher binary's path to tests in the launcher's package through
`CARGO_BIN_EXE_auxtools`, but CI builds the test binaries in one job and copies them elsewhere to
run ([how CI runs the tests](../reload/0025-build-and-release-how-ci-runs-the-tests.md)), so that
path may not exist. `use_launcher` therefore accepts `CARGO_BIN_EXE_auxtools` only if the file
exists, and otherwise `launcher_path` searches near the test binary.

## Applies to

- `tests/support/src/paths.rs`: `use_launcher`, `launcher_path`
