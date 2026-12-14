# Cross-compiling Windows binaries on Linux

CI builds and lints the `i686-pc-windows-msvc` target on Linux, compiling C++ with `clang-cl`
against Microsoft's headers. Because those headers require clang 19 or newer, both `build-windows`
and `clippy` run on `ubuntu-26.04`.

- `/PDBALTPATH:%_PDB%` keeps the build machine's directory out of the PDB path embedded in each
  binary.
- `CARGO_TARGET_I686_PC_WINDOWS_MSVC_RUSTFLAGS` in `ci/msvc/env.sh` replaces the target's
  `rustflags` in `.cargo/config.toml` instead of adding to them, so `env.sh` repeats `+crt-static`
  (see [oldest supported platforms](0023-build-and-release-oldest-supported-linux-and-windows.md)),
  and any flag added for the Windows target in `.cargo/config.toml` must also go in `env.sh`.
- MASM ships only with Visual Studio, so `ci/msvc/bin/ml.exe` stands in for it. When asked to
  assemble a `.asm` file, the script invokes clang on the adjacent `.S` file and marks the object
  with `@feat.00`, matching MASM's `/safeseh`, which the linker requires for every 32-bit object.
- Because CI assembles `execute_instruction_hook.windows.S` while a native MSVC build assembles
  `execute_instruction_hook.windows.asm`, any change to one file must be mirrored in the other.

## Applies to

- `ci/msvc/env.sh`
- `ci/msvc/fetch-sdk.sh`
- `ci/msvc/bin/ml.exe`
- `.cargo/config.toml`
- `.github/workflows/ci.yml`: `build-windows` job and `clippy` job
- `auxtools/src/instruction_hook/execute_instruction_hook.windows.S`
- `auxtools/src/instruction_hook/execute_instruction_hook.windows.asm`
