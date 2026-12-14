# Catching and reporting panics in `auxtools check`

`Snapshot::compile` wraps each proc in `catch_unwind` and returns `Id::CompilerPanicked` on a
panic, so `auxtools check` lists that proc as not checked and carries on. Because a large codebase
can trigger many compiler panics, `check` suppresses Rust's default panic hook while running.

Installing a permanent empty panic hook would also silence uncaught panics, such as a panic in the
parser, leaving the command to exit with no output. Instead, `catching_panics` wraps both the parse
and the compile loop in `catch_unwind` under a scoped hook. On the calling thread, the hook stays
quiet and records the place and message of the last panic. Panics on other threads are forwarded to
the previous hook so they print normally and cannot be mistaken for the panic that ended the check.
A panic that escapes to `catching_panics` is reported as an internal error to include in a bug
report, with exit code 1.

A `catch_unwind` payload carries no location, but the panic hook runs before unwinding and has
already recorded it. `check` passes `not_checked_because` to `Snapshot::known_bugs_describing`,
which invokes it immediately after each failing proc. This relies on procs compiling sequentially
on the calling thread so `Panics::take_last` belongs to the proc just reported. Compiling procs in
parallel would break that association.

## Applies to

- `auxtools-cli/src/cli/check.rs`: `catching_panics`, `Panicked`, `Panics`, `not_checked_because`,
  `check`
- `dmasm/reload/src/reload.rs`: `Snapshot::compile`, `Snapshot::known_bugs`,
  `Snapshot::known_bugs_describing`
