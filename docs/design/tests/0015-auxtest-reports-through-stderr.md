# Reporting `auxtest` results through stderr

The `auxtest` world reports its test results through stderr (`auxtest_out`) rather than `world.log`,
because BYOND redirects or decorates `world.log` output while leaving stderr mostly untouched.

## Applies to

- `tests/auxtest/src/lib.rs`: `auxtest_out`
- `tests/auxtest_host/auxtest_host.dm`: `auxtest_out`
- `tests/test_runner/src/main.rs`: `main`
