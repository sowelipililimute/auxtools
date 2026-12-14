# Strings returned to DM are truncated at a NUL

Functions defined with `byond_ffi_fn` are `extern "C"` entry points called by BYOND, so a panic in
one aborts the world process. `byond_return` runs after the body's panic guard and must not panic,
so it truncates returned strings at the first interior NUL byte instead of calling
`CString::new(...).unwrap()`, which would panic on an interior NUL.

## Applies to

- `auxtools/src/byond_ffi.rs`: `byond_return`
