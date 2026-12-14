# Waiting for signals in tests to avoid races and unchecked assertions

Two test checks rely on extra round-trip signals whose removal leaves the check flaky or vacuous
instead of failing outright.

In the DAP "pause idle world" check, the debug server handles requests before each DM instruction,
so a pause sent as soon as the host logs `dap: idling` can land on the instructions `main_loop` runs
between that log and its `sleep`, pausing `main_loop` instead of the idle world's helper loop.
`main_loop` therefore stores `world.time` in `idle_from` before logging `dap: idling` and reaches
`sleep` in the same tick, and the check polls `world.time > idle_from` before sending the pause so
the evaluation runs in a later tick when `main_loop` is asleep. Removing either the poll or the
`idle_from` assignment makes the check flaky rather than failing.

In `launcher_test`'s `no_debugger` check, after `terminated` the test waits for the stand-in world's
signal that the launcher closed its connection and then sends a `threads` request and waits for an
answer, because only once that request is answered has the debug adapter handled the end of the
connection and printed anything it would about reconnecting. Those two waits are what make the
assertion that the output does not mention reconnecting meaningful, and removing either lets it pass
without checking anything.

## Applies to

- `tests/dap_test/src/groups/pausing.rs`: pause idle world check
- `tests/dap_test_host/main.dm`: `main_loop`, `idle_from`
- `tests/launcher_test/src/main.rs`: `no_debugger`
