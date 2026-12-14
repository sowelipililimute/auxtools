# Rebooting test worlds from their own loop

Tests reboot the debug and hot reload host worlds by evaluating `request_reboot()`, which only sets
`reboot_requested` so `main_loop` exits its loop and calls `world.Reboot()`.

A `world.Reboot()` that succeeds closes the debugger connection without answering (see
[ending and rebooting a world](../cli/0010-ending-and-rebooting-a-world.md)), whereas the `eval`
helpers in `debug_test` and `hot_reload_test` panic unless they receive `Response::Eval(Ok(..))`.
`request_reboot()` answers first, and the reboot follows a tick or so later, after which the test
waits for the connection to close (`wait_closed`).

## Applies to

- `tests/debug_test_host/debug_test_host.dm`: `request_reboot`, `main_loop`
- `tests/hot_reload_test_host/main.dm`: `request_reboot`, `main_loop`
