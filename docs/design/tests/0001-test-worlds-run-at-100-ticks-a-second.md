# Running test worlds at 100 ticks per second

Every test host world sets `fps = 100` on `/world` and runs DM code every tick, so debug server
requests wait about one tick (10 ms) instead of BYOND's 100 ms default. The debug server answers
only while DM code runs, and the [idle-world waker](../debug-server/0020-the-idle-world-waker.md)
does not help here because a world with a per-tick loop never looks idle.

The debug, DAP, and hot reload hosts run `main_loop`, which sleeps `world.tick_lag` each round. The
launcher's attach host has no per-tick loop of its own (`run_until_stopped` sleeps a tenth of a
second), so it relies on the launcher's `/proc/auxtools_keepalive`, which sleeps `world.tick_lag`
each round. Removing `fps = 100` or the per-tick loop leaves the suites correct but much slower.

## Applies to

- `tests/dap_test_host/main.dm`: `/world` `fps`, `main_loop`
- `tests/debug_test_host/debug_test_host.dm`: `/world` `fps`, `main_loop`
- `tests/hot_reload_test_host/main.dm`: `/world` `fps`, `main_loop`
- `tests/launcher_test_host/attach_host.dm`: `/world` `fps`, `run_until_stopped`
- `debug_server/src/launched.rs`: `auxtools_keepalive` in the launcher world code
