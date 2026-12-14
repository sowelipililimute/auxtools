# Holding and lending the debug server

At most one live `&mut Server` may exist at a time. BYOND enters `DEBUG_SERVER` through the
instruction hook, runtime error handler, launcher proc hooks, Windows crash handler, and panic
recovery in `guard`. While handling an entry, the server runs DM code of its own: evaluations,
conditions, assembly, hot reloads (including global initializers), skin and client script reloads,
`Reconnect`, `#skin` and `#script` console commands, hover and in-list reads, and variable writes
(where BYOND's release of the old value can run a datum's `Del()`). Taking a second `&mut Server`
from `DEBUG_SERVER` inside that DM breaks Rust's aliasing rules, because the compiler may assume
fields written only through the inner reference (such as whether code went to the background or an
evaluation's runtime error) did not change across the call. Re-entering the hook's normal path
outside evaluations could also let a breakpoint or runtime error in server-run DM trigger a nested
pause, or start one request inside another (such as a pause request entering a nested pause loop
while waiting for an evaluation).

## Holding the server

`SERVER_HELD` is an `AtomicBool` with no thread-local storage, set across every `guard_server` call
(including nested ones). The outermost `guard_server` clears it only after `settle` and any pending
give-up so nothing can re-enter while `guard_server` still holds its `&mut Server`.
`DebugServerInstructionHook` stores no `Server` reference, takes one only when not held, and runs
no DM on its fast path.

`free_server` returns nothing while held, so `on_server` and `guard` never take a second reference.
A panic caught while held is counted without recovering the outer frame's server. On the third
consecutive panic (see
[stopping panics and world shutdowns at `guard`](0016-panics-and-world-ends-stop-at-guard.md)),
`settle` removes all breakpoints at once and stores the reason in `GIVING_UP` because
`Stepper::stop` and `Server::give_up` need the server. The outermost `guard_server` finishes
`give_up` on its server unless the world ended meanwhile. Likewise, `settle` recovers the server
after a panic only if the world did not end during the call.

`Stepper` lives on `Server`, reached through the `&mut Server` the hook already has, rather than in
a `thread_local!` (a lookup on every instruction on BYOND's thread, calling `__tls_get_addr` in a
Linux `.so`) or a `static mut` (nothing ties it to BYOND's thread). State that callbacks write while
held lives in statics outside `Server`: `EVAL_RAN`, `EVAL_ERRORS`, `STEPPED_OVER_WHILE_HELD`, and
`GIVING_UP` (last frame, evaluation errors, breakpoints stepped over while held, and pending
give-up). The evaluation statics are cleared before DM runs and read after BYOND returns.

## Deferring value releases while held

Releasing a BYOND value that the server holds can drop a datum's last reference and run its `Del()`,
which can end or reboot the world. The server drops values in many places: ending a pause drops the
pause state and stack snapshot, `invalidate_stacks` drops the stack snapshot after evaluations, an
evaluation's result is dropped after it is shown, a watch replaces its last value, and a variable
write drops the old value. Checking for a world end after each drop site was rejected because there
are too many sites, drops also happen inside `Drop` implementations and during unwinding, and a
check reached after an unnoticed world end never fires.

`guard` and `guard_server` therefore hold BYOND value releases for their entire run (see
[state that ends with a world](../auxtools/0028-state-that-ends-with-a-world.md) for how
`auxtools::internals::held_releases` records and forgets them). The debug server's `release_held`
drains the recorded releases after the server is no longer in use: at the end of `guard`, at the end
of `on_server` when it took the free server (not when it borrowed the lent one), and in the
instruction hook after `attend` returns.

`release_held` does nothing while any `guard_server` frame is live (`SERVER_FRAMES` is not 0).
Otherwise it sets `SERVER_HELD` for the duration of the release (unless it is already set), calls
auxtools' `release_held`, then clears `SERVER_HELD` and re-arms the breakpoints stepped over while
held (`rearm_stepped_over_while_held`), the same way the outermost `guard_server` does when it ends.
Any `Del()` triggered by the server's value releases therefore runs as held DM and never pauses on a
breakpoint or a runtime error (the hook steps over breakpoints while held, and they stay active
afterward). Because no `guard_server` frame is live and nothing holds a `&mut Server`, any world end
that `Del()` causes drops the server immediately, the same way as a world end caused by the world's
own code.

Non-string values the debugger drops while paused stay alive until the pause ends, one batch per
stop, and are released then. For example, setting a local variable that holds a datum's last
reference to `null` while paused deletes the datum after resuming.

## Callbacks and requests while held

Before running its own DM, the server calls `hear_all` so the held path sees every instruction even
when the fast path narrowed the hook to a few opcodes. While held, the hook avoids `Server`: it
feeds coverage and the profiler (as evaluation time), records the running frame so an evaluation can
tell whether its code went to the background, and steps over breakpoints into
`STEPPED_OVER_WHILE_HELD`, re-arming them at the next instruction seen while held and when the
outermost `guard_server` ends (by then BYOND has run the instruction) and forgetting them when all
breakpoints are removed. It handles no requests, takes no step actions, and never pauses, so a pause
cannot interrupt a long-running evaluation.

While held, `handle_runtime` records the error for the evaluation (unless a `try` above the
expression catches it). Ordinary evaluations never pause. An interactive evaluation
(`Request::EvalInteractive`) installs a one-shot `INTERACTIVE_POLICY` filter around its lent stub
call. On the first matching uncaught runtime whose active stack includes `/proc/auxtools_expr_stub`,
`handle_runtime` consumes the policy, releases `EVAL_ERRORS`, and re-enters the server through
`on_server` to run `Server::inspect_eval_runtime`. Later errors in the same evaluation accumulate as
ordinary diagnostics without stopping again. Setup waiting for the debugger
(`process_until_configured`) runs inside `guard_server` with `waiting_to_start` set, so
pre-configuration evaluations never install the interactive policy and still record their runtime
error instead of reporting that the code slept.

`Server::process` handles every pending request in one pass and pauses afterward if any asked to,
combining the flag with `|=` rather than `||` so short-circuiting does not dequeue and drop every
request after the first that asked for a pause.

## Lending the server

Only an evaluation's call into its stub (`compile_and_run_expr`) lends the server across the call
into BYOND, because launcher hooks must reach `Server` when that DM ends or reboots the world
(`world.Del()`, `world.Reboot()`) to notify and disconnect clients, wait for a coverage report
before a reboot, or note that the world continues after a failed `world/Del()`, and because an
interactive evaluation's runtime callback reaches `Server::inspect_eval_runtime` through the same
loan. While held, `on_server` uses `SERVER_LENT` if present: deriving the inner reference from the
innermost live one satisfies Rust's aliasing rules, whereas taking a second from `DEBUG_SERVER` does
not. On return, `lend` restores the previously lent server to `SERVER_LENT` only if the world did
not end during the call. While held and not lent, `on_server` does nothing, so launcher hooks and
the crash handler do nothing from other server-run DM (reloads, reads, writes, assembly, and
`Server::evaluating` paths such as skin and script reloads, `Reconnect`, `#skin` and `#script`
console commands, and in-list values).

## Inspecting an evaluation runtime error

`inspect_eval_runtime` never clears `SERVER_HELD` or takes a second `&mut Server`. It saves and
restores `EVAL_RAN` and `EVAL_ERRORS`, swaps the outer `Pausing` into `EvalInspection::Inspecting`
so outer variable references, sleeping-frame IDs, holds, claimants, and stepper state stay intact,
and replies to the initiating `EvalInteractive` with `Response::EvalPaused` before entering a
restricted receive loop (`Wait::Owner`). While inspecting:

- Only the owning client may read the truncated evaluation stack, its scopes, variables, and
  read-only expressions. Other clients receive the outer pause status from `Request::Status` and
  `Response::EvalBusy` for conflicting requests.
- DM execution, stepping, writes, reloads, and breakpoint or watch edits are refused with
  `Response::EvalBusy`. Read-only hovers and completions also refuse type paths (`Term::Prefab`)
  because `AssembleEnv::type_value` invokes `text2path` through `/proc/auxtools_expr_stub`.
- Shutdown and reboot requests (`world.Del()` and `world.Reboot()` with `frame_id: None` and
  `ending: true`) leave inspection and defer execution until the original stub returns. If the
  ending returns without terminating the world (such as a declined reboot), the server sends an
  unsolicited canceled `Response::EvalFinished` event to the owner. Arbitrary `ending: true`
  commands are refused with `Response::EvalBusy`. Owner disconnect abandons inspection
  automatically even when another debugger stays connected.
- **Abandonment limit:** After `inspect_eval_runtime` returns, BYOND runs its original runtime
  handler and continues unwinding normally. Abandoning inspection (`FinishEval { abandon: true }`)
  suppresses further stops, discards the return value, skips frame parameter writeback, and returns
  a cancellation error, but it cannot reverse earlier side effects or forcibly stop enclosing DM
  code from executing later instructions.
- **Panic unwind cleanup:** `handle_eval_interactive` holds an `InteractiveEvalGuard` across
  `eval_expr` so a direct unwind through `handle_eval_interactive` resets `eval_inspection` to
  `Idle` before `guard_server` runs `recover_from_panic`, while a panic caught inside a nested lent
  call still marks the state `Abandoned` for the surviving outer evaluation to observe.

## World end while held

Experiments on Linux and Windows (BYOND builds `515.1637` and `516.1689`) show that when DM run by
the debug server ends or reboots the world (`world.Del()`, `world.Reboot()`), BYOND invokes
`debugger_shutdown` while `guard_server` frames are still live, and the next world's
`install_server` runs only after the outermost `guard_server` frame has returned. The next world
does not load while those frames are live.

Dropping the server inside `debugger_shutdown` would leave outer `guard_server` frames with a
dangling `&mut Server`. Tearing the server down inside `debugger_shutdown` through a second
`&mut Server` taken from `DEBUG_SERVER` was rejected because the outer frames still hold theirs,
which breaks Rust's aliasing rules.

`DEBUG_SERVER` therefore holds the server in a `Box`, and `SERVER_FRAMES` counts live `guard_server`
frames. `debugger_shutdown` clears `SERVER_HELD`, `SERVER_LENT`, and `GIVING_UP` (so the next
world's server is not treated as held or lent and a pending give-up is never finished on the next
world) and takes the server out of `DEBUG_SERVER`:

- When `SERVER_FRAMES` is 0, it drops the server immediately.
- Otherwise it calls `Server::stop_accepting`, which touches only the static `ACCEPTOR` so incoming
  connections wait for the next world's server, and keeps the boxed server in `ENDED_WHILE_HELD`
  without freeing it. Because the next world loads only after the frames return, at most one server
  can sit in `ENDED_WHILE_HELD`.

When the outermost `guard_server` returns, `abandon_ended_server` calls `Server::abandon` on the
parked server. `Server::abandon` drops its clients to close their connections, answers any
connection still queued for it with `Disconnect`, and leaks the server with `std::mem::forget`
instead of dropping it. Dropping it would run `Drop for Server`, which calls `remove_client` for
each client to restore breakpoint code, discard the profile and coverage, and release values, all of
which act on a world that has already ended. The leak occurs only when DM run by the debugger ends
the world.

In `launched::start`, if an evaluation run during `process_until_configured` ends the world before
the server is installed, `debugger_shutdown` finds no server in `DEBUG_SERVER`. `start` therefore
calls `Server::stop_accepting` (so the next world can listen for debuggers instead of failing with
`"a debug server is already running"`) and then `Server::abandon` instead of dropping the server.
See [stopping panics and world shutdowns at `guard`](0016-panics-and-world-ends-stop-at-guard.md)
for how server-run DM paths detect the world end and unwind with `WorldEnded` so outer frames stop
using the ended server.

## Applies to

- `debug_server/src/lib.rs`: `DEBUG_SERVER`, `SERVER_HELD`, `SERVER_LENT`, `SERVER_FRAMES`,
  `ENDED_WHILE_HELD`, `server_held`, `free_server`, `guard`, `guard_server`, `settle`, `give_up`,
  `GIVING_UP`, `on_server`, `lend`, `debugger_shutdown`, `abandon_ended_server`, `release_held`,
  `DebugServerInstructionHook`, `attend`, `overhear`, `install_server`
- `debug_server/src/instruction_hooking.rs`: `Stepper`, `handle_runtime`, `passes`,
  `Server::handle_instruction`, `STEPPED_OVER_WHILE_HELD`, `runs_while_held`,
  `rearm_stepped_over_while_held`, `unhook_all`
- `auxtools/src/instruction_hook.rs`: `hear_all`
- `debug_server/src/server.rs`: `Server::process`, `Server::handle_request`, `Server::stepping`
- `debug_server/src/server/sessions.rs`: `Server::abandon`, `Server::stop_accepting`, `Wait::Owner`,
  `Server::answer_to`, `Server::send_event_to`
- `debug_server/src/server/pause.rs`: `EvalInspection`, `Server::inspect_eval_runtime`,
  `inspection_action`
- `debug_server/src/server/eval.rs`: `Evaluation`, `EVAL_RAN`, `EVAL_ERRORS`, `INTERACTIVE_POLICY`,
  `InteractiveEvalGuard`, `Evaluation::runs`, `Evaluation::ran`, `Evaluation::begin`,
  `Evaluation::forget_error`, `Evaluation::take_error`, `Evaluation::runtime`,
  `Evaluation::take_interactive_stop`, `Evaluation::callee_notes`, `compile_and_run_expr`,
  `eval_expr`, `handle_eval_interactive`, `Server::evaluating`, `Server::lend`
- `debug_server/src/server/reading.rs`: `read_expr_in`, `handle_read_in`
- `debug_server/src/server/reload.rs`: `apply_hot_reload`
- `debug_server/src/launched.rs`: `start`, `world_new`, `world_del`, `world_reboot_declined`,
  `spawn_inbox`, `spawn_next`, `spawn_done`
- `debug_server/src/crash_handler_windows.rs`: `exception_filter`
