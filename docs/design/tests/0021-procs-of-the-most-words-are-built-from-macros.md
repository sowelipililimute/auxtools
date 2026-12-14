# Building maximum-size 65,535-word test procs from macros

A BYOND proc holds at most 65,535 bytecode words, and the host worlds build procs of exactly that
size from nested macros (`BIG_MAX` in the `auxtest` host, `BIG_PROC` in the hot reload host). In the
`auxtest` host, `BIG_TWINS` defines both procs on one line so they share code (see
[shared code entries for identical procs](0022-dreammaker-gives-procs-with-the-same-code-one-entry.md)).

The macro sums are tuned to 65,535 words, so changing `BIG1` or the sums breaks the tests. A larger
proc does not compile. Any other size fails `auxtest`'s exact-size check, and `hot_reload_test`'s
line-move check gets its refusal ("cannot update a 65535-word proc whose local or parameter names
differ") only at exactly 65,535 words.

Nothing in the hot reload host uses `BIG_PROC`. The test that needs it adds a use during a reload so
the other reloads do not parse a proc that large, and adding a use directly to the host slows every
reload test.

## Applies to

- `tests/auxtest_host/auxtest_host.dm`: `BIG1` to `BIG_MAX`, `BIG_TWINS`
- `tests/hot_reload_test_host/reload.dm`: `BIG1` to `BIG4K`, `BIG_PROC`
