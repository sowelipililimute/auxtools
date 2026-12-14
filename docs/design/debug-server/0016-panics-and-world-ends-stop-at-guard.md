# Stopping panics and world shutdowns at `guard`

A Rust panic unwinding across BYOND's `extern "C"` call into the debug server aborts DreamDaemon. DM
code run by the server can also shut down or reboot the world (`world.Del()`, `world.Reboot()`),
leaving the ended world's state invalid while outer Rust frames are still live (see
[holding and lending the debug server](0053-holding-and-lending-the-debug-server.md) for how the
server itself is kept alive until those frames return). BYOND entry points that do server work
therefore run inside `guard` or `guard_server`, which stop both panics and `WorldEnded` unwinds
before they cross the FFI boundary.

- After three consecutive panics (`LOST`), or a panic during recovery itself, the debugger gives up:
  it removes all breakpoints, stops handling instructions, ends any active step and forgets
  stepped-over breakpoints (see
  [a breakpoint opcode never reaches BYOND](0003-a-breakpoint-opcode-never-reaches-byond.md)), tells
  clients why and refuses them, and leaves the world running without a debugger. Any call that
  returns normally resets the panic count.
- Panic recovery and giving up run while the server is still held. When a panic happens while an
  outer frame already holds the server, giving up is deferred until that frame finishes (see
  [holding and lending the debug server](0053-holding-and-lending-the-debug-server.md)).
- `WorldWatch` is the only reader of `WORLD_ENDS`: `WorldWatch::start` records the counter before
  entering BYOND, `ended` reports whether the world shut down since, and `stop_if_ended` unwinds
  with `WorldEnded` if it did. `guard` and `guard_server` catch `WorldEnded`, turn it into the
  error `"the world shut down"`, and do not count it as a panic. Any `Value` dropped during that
  unwind is held and then forgotten (see
  [state that ends with a world](../auxtools/0028-state-that-ends-with-a-world.md)).

Every path that runs DM while holding the server stops with `WorldEnded` when the world ends so
outer frames do not keep acting on the ended world or server:

- An evaluation's stub call skips restoring `try` handlers and the stub's locals table because those
  IDs and frames belong to the ended world, leaks the returned value and its arguments, forgets the
  run's string references without releasing them, and unwinds with `WorldEnded`.
- `Server::evaluating` (skin and client script reloads, `Reconnect`, `#skin`, `#script`, and in-list
  values) stops with `WorldWatch::stop_if_ended` after its work.
- `skin::run` and the assembly environment's `eval_with` unwind on `StubRun::WorldEnded` so callers
  do not treat a world shutdown as an ordinary failure and continue running.
- `in_list_values` checks right after its call into DM, before reading the result.
- Hot reload (`apply`) checks after running global initializers and after each run-once initializer.
- `set_variable` checks after `write_variable`, because BYOND's own write releases the variable's
  old value and can run a datum's `Del()`.

`WORLD_ENDS` is not public, and `call_with_locals`, `Evaluation::run_stub`, and `launched::start`
check for world shutdown through `WorldWatch`.

## Applies to

- `debug_server/src/lib.rs`: `WorldEnded`, `WORLD_ENDS`, `WorldWatch`, `LOST`, `guard`,
  `guard_server`, `settle`, `give_up`, `GIVING_UP`
- `debug_server/src/server.rs`: `Server::recover_from_panic`
- `debug_server/src/server/eval.rs`: `call_with_locals`, `Evaluation::run_stub`,
  `compile_and_run_expr`
- `debug_server/src/assemble_env.rs`: `CodeStrings::forget`
- `debug_server/src/skin.rs`: `run`
- `debug_server/src/hot_reload.rs`: `apply`, `in_list_values`
- `debug_server/src/server/values.rs`: `set_variable`
