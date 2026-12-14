# Using long path names for copied test worlds on Windows

On Windows, `dap_test` expands a copied world's directory to its long path name via `long_name`
(`GetLongPathNameW`) before building it. Windows can give the temporary directory an 8.3 short name
such as `RUNNER~1` on CI runners, and under an 8.3 path DreamMaker rejects included `.dmf` and
`.dms` files as outside the world and fails the build.

## Applies to

- `tests/dap_test/src/groups/reloading.rs`: `long_name`
- `tests/dap_test/src/groups/skins.rs`: caller of `long_name`
- `tests/dap_test/src/groups/scripts.rs`: caller of `long_name`
- `tests/dap_test/src/groups/breakpoints.rs`: `files_with_one_name`
