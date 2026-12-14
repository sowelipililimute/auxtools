# Recording and reporting line and branch coverage

Coverage records source line hits (from DreamMaker `DbgLine` instructions) and bytecode branch hits
(from conditional and multiway control-flow instructions), pushes results when a world ends or may
be ending, and writes LCOV and Cobertura reports in the launcher.

## Recording in the world

Only `DEBUG` builds emit `DbgFile` and `DbgLine` (see
[`DbgFile` and `DbgLine`](0006-how-dbgfile-and-dbgline-are-read-and-kept.md)), so
`Request::Coverage` fails on worlds without debug information. `coverage::enter` reads the line from
the `DbgLine` operand (the frame's `line` field still holds the previous line until `DbgLine` runs)
and the file from the context's `filename`, which the preceding `DbgFile` set. The recorder copies a
file name the first time it sees its string ID so it never reads a string BYOND may have freed
before the report is built, and ignores lines at or above `MOST_LINES` so a large operand cannot
grow a file's hit vector without bound.

Branch discovery uses `dmasm::scan_for` on unpatched bytecode rather than duplicating operand
decoding, keeping decisions in `BRANCH_OPCODES` with at least two distinct valid instruction-start
destinations (binary `[fallthrough, target]`, multiway in encoded table order including defaults).
Unlike line discovery, it retains the active line across executable instructions so multiple
decisions on one line map to it, excluding `HELPER_FILE`, line `0`, and lines at or above
`MOST_LINES`.

While recording and nothing else needs the hook, `hear_only` starts with `Throw`, `DbgLine`, and
`BRANCH_OPCODES` (see
[instruction hook](../auxtools/0008-how-the-instruction-hook-enters-from-byonds-dispatcher.md) and
[jump-table locking](../auxtools/0009-the-opcode-jump-table-is-rewritten-only-under-one-lock.md)).
On each unseen `(proc ID, bytecode address)`, `HeardOpcodes` adds every successor's original opcode
and triggers `hear_all()` so `rest()` installs the expanded set. Rewriting the jump table per branch
or patching every branch target were rejected for lock contention and code-mutation complexity. The
trade-off is that common opcodes (`GetVar`, `SetVar`, `PushInt`, `Ret`) join the heard set on real
codebases, leaving only non-successor opcodes at native speed. Release-build benchmarks on Linux
`516.1689` measured `2.2x` wall time on mixed branch-and-call loops and `3.0x` on tight post-warmup
variable loops (vs `1.1x`–`1.2x` for line-only coverage). Because `rest()` returns at once unless
`hears_all()` is true, any code changing the resting set must call `hear_all()` first.

`PendingBranch` is keyed by BYOND proc instance ID (`argslist_idx`, see
[identifying frames](0001-identify-frames-by-proc-instance-id.md)) rather than context address so
tracking survives sleeps, nested evaluations, and recursive calls. `handle_runtime` clears the
failing frame's pending entry so an unwinding runtime error raised before a successor runs cannot
leak into a later call reusing that instance ID. `coverage::enter` also runs while the server is
held, counting world procs called by evaluations or reloads, and coverage is independent of the
profiler.

A line counts only when a non-debug instruction follows its `DbgLine` (`Code::lines_with_code`).
`coverage::enter` reads `DbgLine` through `original_dbg_line` (recovering both words when an exact
breakpoint is armed on `DbgLine`) and skips `DbgLine` followed by `DbgLine` or `DbgFile`, keeping
DreamMaker's inserted `.dme` position from listing empty `.dme` lines or double-counting a proc's
first line. Zero-hit lines and branches come from scanning each current proc's `original_code` on
stop (`current_procs`, `Recording::build_report`), dropping hits for missing lines or sites and
excluding unlinked procs removed by hot reload, `HELPER_FILE`, and auxtools-installed helpers
(`is_installed_helper`, keeping world-defined `auxtools_*` procs). After a reload, line hits apply
to whatever that file and line hold at the end, branch hits from replaced bytecode overlay only on
matching `(file, line, decision, opcode, successor count)`, and resuming after a sleep does not
recount the line.

## Ownership and delivery

One recording runs per world, owned by the requesting client (`Sessions::covering`). There is no
stop request, and a second `Request::Coverage` fails while one runs. Coverage is pushed unsolicited
because the CLI collects whole-world coverage from worlds that end themselves (unit-test worlds),
where no client can ask after the process exits. Recording ends on shutdown, reboot, or a possible
end (sending `Response::CoverageEnded` to the owner), or is discarded on owner disconnect
(`remove_client`) or panic recovery (`recover_from_panic`). A terminated or crashed world sends
nothing, and its coverage is lost.

On a clean shutdown, `world_shutting_down` builds and sends `CoverageEnded` before
`Response::ShuttingDown` while procs and strings are still loaded (building the report scans every
proc), and when it has just sent coverage it drains writers for `COVERAGE_PATIENCE` instead of its
usual wait. Two `world_del` branches are ambiguous. First, `del(world)` destroys the world and exits
with code `0` even when `world/Del()` raises a runtime error before `..()`, whereas an evaluated
`world.Del()` that fails leaves the world running (see
[ending and rebooting](../cli/0010-ending-and-rebooting-a-world.md)), and the debug server cannot
tell the two apart (this is common: unit-test runs ending with `del(world)` after a failing
`world/Del()` must still get their report). Second, a world can call `del(world)` inside
`world/Reboot()`, so the rebooting branch can run for a world that is ending. In both branches,
`world_may_end` sends `CoverageEnded` with everything so far, waits up to `COVERAGE_PATIENCE`
(`wait_until_sent`) until that frame is written to the owner's connection because an exiting process
does not wait for the writer thread (see [client connections](0017-client-connections.md)), and
starts a new recording for the same owner only if that owner is still connected. If the world keeps
running the client sums the parts, and in a real reboot the new recording is discarded when the
world unloads (`coverage_shutdown`).

## Launcher collection and reports

`auxtools launch --lcov` and `--cobertura` record from the world's first instruction. Whenever
coverage is requested, even with `--no-hot-reload`, `Adapter::start` sets `AUXTOOLS_DEBUG=wait` so
the world waits for `Request::Configured` (see
[attaching to DreamDaemon](0021-attaching-to-a-launched-dreamdaemon.md)), and on every connection
(first load and each reconnect after a reboot) `Adapter::connected` sends `Request::Coverage` before
`Configured` so global initializers are covered on every world load. If the request fails, the
launcher says coverage is disabled and lets the world run. Launcher-managed coverage is CLI-only:
`LaunchArguments::coverage` is `#[serde(skip)]` so a DAP launch request cannot set it, and
`Output::coverage` does nothing for a DAP client.

The launcher collects every `CoverageEnded` until the world process exits and merges them by file in
`Report::add`, summing line and branch hits (keyed by `(line, proc, decision, branch count)` so
block numbering is stable across merge orders and reboots) so a run with reboots gives one report. A
missing report decides the launcher's exit code only when the world itself exited `0`, while a
failed or terminated world keeps `WORLD_FAILED`. The launcher writes report files itself to keep
formatting code out of the debug library, by hand with no added dependency (a crate route through
`grcov` was rejected because it pulled in over a hundred packages). File names are DreamMaker's
debug file names with backslashes turned into slashes (see
[debug file names](../cli/0031-mapping-debug-file-names.md)). `Report::lcov` writes `BRDA` (`-` for
never-evaluated decisions and `0` for untaken siblings), `BRF`, and `BRH` before `LF` and `LH`.
`Report::cobertura` aggregates per-line decisions into `branch="true"` and `condition-coverage`,
writes root branch totals and root/package/class `branch-rate` (`0` when no branches exist), and
keeps `complexity="0"`.

## Applies to

- `debug_server/src/coverage.rs`: `Recording`, `HeardOpcodes`, `PendingBranch`, `BRANCH_OPCODES`,
  `discover_branches`, `enter`, `runtime_error`, `with_heard`, `start`, `stop`, `discard`,
  `current_procs`, `Recording::build_report`, `MOST_LINES`, `coverage_shutdown`
- `debug_server/src/code_index.rs`: `Code::lines_with_code`
- `debug_server/src/instruction_hooking.rs`: `rest`, `handle_runtime`, `original_dbg_line`
- `debug_server/src/lib.rs`: `DebugServerInstructionHook::handle_instruction`
- `debug_server/src/server/coverage.rs`: `Server::coverage`, `Server::coverage_ended`,
  `Server::world_may_end`
- `debug_server/src/server/sessions.rs`: `Sessions::covering`, `remove_client`,
  `world_shutting_down`, `wait_until_sent`, `COVERAGE_PATIENCE`
- `debug_server/src/server.rs`: `recover_from_panic`
- `debug_server/src/launched.rs`: `world_del`, `start`, `is_installed_helper`
- `auxtools/src/instruction_hook.rs`: `hears_all`, `hear_only`, `hear_all`
- `auxtools-protocol/src/messages.rs`: `Request::Coverage`, `Response::CoverageEnded`,
  `CoveredBranch`
- `auxtools-cli/src/coverage.rs`: `Report`, `Report::add`, `Report::lcov`, `Report::cobertura`
- `auxtools-cli/src/adapter/lifecycle.rs`: `Adapter::record_coverage`, `Adapter::connected`,
  `Adapter::start`
- `auxtools-cli/src/adapter.rs`: `LaunchArguments`
- `auxtools-cli/src/dap.rs`: `Output::coverage`
- `auxtools-cli/src/cli/launch.rs`: `report_coverage`, `run`, `WORLD_FAILED`
