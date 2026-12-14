# Dependencies and the dev build profile

`dreammaker` and `dap-types` come from the auxtools fork of SpacemanDMM because dmasm's proc
compiler relies on parser fixes that are in the fork and not upstream.

`auxtools` does not re-export `byond-scan`. `debug_server` depends on `byond-scan` directly, and
the `check_recipes` example names `byond_scan` directly. Re-exporting a 0.x crate would make it
part of `auxtools`'s public API, turning future `byond-scan` 0.x releases into breaking changes for
`auxtools`.

`[profile.dev.package.byond-scan]` compiles `byond-scan` at `opt-level = 3` in dev builds because
unoptimized scanning takes several seconds instead of a fraction of a second. Resolving every recipe
for BYOND 516.1687 on Windows with `check_recipes` in a dev build takes 5.2 seconds with only
`auxtools` optimized, 0.08 seconds with only `byond-scan` optimized, and 0.08 seconds with both.
Optimizing `auxtools` itself saves nothing measurable, so neither the workspace nor the user
instructions ask for it. Because Cargo ignores a dependency's own profile settings, downstream
crates must set this override in their own `Cargo.toml`.

## Applies to

- `Cargo.toml`: `[workspace.dependencies]`, `[profile.dev.package.byond-scan]`
- `auxtools/Cargo.toml`: `byond-scan`
- `debug_server/Cargo.toml`: `byond-scan`
