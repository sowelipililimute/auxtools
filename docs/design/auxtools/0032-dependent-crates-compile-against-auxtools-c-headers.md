# Dependent crates compile against auxtools' C++ headers

Dependent crates that wrap BYOND functions in C++ compile against `auxtools/src/hooks.h` and
`auxtools/src/raw_types/funcs.h`, which ship in the crate through `/src` in `auxtools/Cargo.toml`.
Both pieces of C++ link into one binary and share `AuxtoolsException` from `hooks.h` (and the single
`current_jmp` definition in `funcs.cpp` on MinGW), so a runtime error thrown by auxtools'
`runtime_hook` is caught by the dependent's `BYOND_CATCH`.

`auxtools/Cargo.toml` sets `links = "auxtools"`. When `internals` is on, `auxtools/build.rs` emits
`cargo:include=<manifest dir>/src`, which Cargo passes to direct dependents only, as
`DEP_AUXTOOLS_INCLUDE`. The includes are spelled `#include "hooks.h"` and
`#include "raw_types/funcs.h"`. Without `internals`, or in a crate that reaches `auxtools` through
another crate, the variable does not exist. `links` also allows only one `auxtools` package in a
build graph; two copies could not coexist anyway, because both define the same `extern "C"` names.
The headers are part of `internals`, so they carry no semver promise: a release may rename or remove
anything in them.

`hooks.h` holds `Value`, `clean`, `AuxtoolsException`, `RuntimeContext`, the Linux `regparm` macros,
and `INTERCEPT_RUNTIMES`, `BYOND_TRY`, and `BYOND_CATCH` (with `RestoreJmpBuf` for the MinGW build,
which uses `setjmp` in place of C++ exceptions). `funcs.h` declares the `*_byond` pointers that
auxtools resolves at init, each with an `Fn<name>_byond` alias. The type is written once, in
`funcs.h`, which `funcs.cpp` and `hooks.cpp` both include. A pointer auxtools does not resolve stays
with the dependent that needs it.

`remove_from_list_byond` and `get_length_byond` are deliberately not declared. Their calling
conventions change across Linux builds (see
[BYOND calling conventions and single-byte `Value` tag masking](0002-calling-conventions-of-byond-functions-and-masked-value-tags.md)),
so a plain typed pointer would be wrong on some builds. Only auxtools' own wrappers call them.

A dependent's wrapper follows the same rules as auxtools' own (see
[Catching BYOND runtime errors in C++](0001-byond-runtime-errors-are-caught-in-c-and-never-unwind-through-rust.md)).
It starts with `INTERCEPT_RUNTIMES`, which returns `0` while the runtime detour is not enabled and
otherwise sets up the `RuntimeContext`. It puts the BYOND call inside `BYOND_TRY` and `BYOND_CATCH`,
and masks the tag of each `Value` with `clean` before passing it to BYOND.

## Applies to

- `auxtools/src/hooks.h`: `Value`, `clean`, `AuxtoolsException`, `RuntimeContext`,
  `INTERCEPT_RUNTIMES`, `BYOND_TRY`, `BYOND_CATCH`, `RestoreJmpBuf`
- `auxtools/src/raw_types/funcs.h`: `DECLARE_byond`, `get_string_id`, `inc_ref_count`,
  `dec_ref_count`, `get_string_table_entry`
- `auxtools/src/raw_types/funcs.cpp`: `current_jmp`, `remove_from_list_byond`, `get_length_byond`
- `auxtools/Cargo.toml`: `links`
- `auxtools/build.rs`: `CARGO_FEATURE_INTERNALS`
- `tests/auxtest/build.rs`: `DEP_AUXTOOLS_INCLUDE`
- `tests/auxtest/src/header.cpp`: `auxtest_header_string_id`, `auxtest_header_call`
