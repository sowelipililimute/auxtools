# Every-call observers

`auxtools::internals::observers` (an internal module, not covered by semver) holds four observers
that run for every proc call reaching the `call_proc_by_id` detour, hooked or not: the unhandled
call observer, the call profiler, the sleep watch, and the caller-reader bracket. A raw hook sees
only calls to its own proc, so they sit in the detour.

## The gating bit

Setting an observer sets `OBSERVERS_ARMED` in `PROC_CALL_WORK_PENDING`, the byte that also holds
`QUEUED_WORK` (see
[running proc hooks and per-call work without holding locks](0004-proc-hooks-and-per-call-work-run-without-holding-a-borrow-or-lock.md)),
and every call then takes the trampoline. Sharing the byte keeps `call_proc_by_id_entry`'s fast
path at the same instructions (see
[calling BYOND's original `call_proc_by_id` from the detour](0003-how-the-call-proc-by-id-detour-calls-byonds-original.md)).
A caller-reader bracket with no readers matches no call and leaves the bit clear.

## Unwinding

`CallingProcScope` and `CallerReaderScope` undo their work in destructors, because the trampoline's
callback can raise a BYOND runtime error as a C++ exception (see
[catching BYOND runtime errors in C++](0001-byond-runtime-errors-are-caught-in-c-and-never-unwind-through-rust.md)),
and a calling proc or a built frame left behind would be wrong for every later call.
`ProfileSample` has no destructor, so a sample an exception unwinds through gets no `end`.

A runtime error inside an interpreted callee does not unwind through the trampoline: the callee's
own `exec_proc` catches it and `call_proc_by_id` returns normally (checked on Windows `516.1689`
with `CRASH` and with the recursion limit, each under the caller's `try`). No test makes an
exception unwind through the trampoline, so the destructors' unwind path is untested.

## Hook answers and the profile sample

A raw answer of `2` (see [raw proc hooks](0026-raw-proc-hooks.md)) means the hook already did part
of the call's work, such as native code that gave up partway and has the DM code rerun the call.
Its sample is not restarted, so the hook's time and the DM code's are one sample with `hooked` set.
After any other answer except `1`, or with no hook, no hook ran any of the call: the sample
restarts with new excluded and children baselines (so nothing is subtracted twice) and the hook's
time stays in the caller's self time.

The sleep check runs after the sample closes, so the sleep observer's work lands in the calling
proc's sample rather than the callee's.

## Profile time

`call_proc_by_id_profile_excluded` is a running total of excluded ticks: the time spent in `begin`
and `end`, plus whatever `add_profile_excluded_ticks` adds. A closing sample subtracts the change
in that total across its span, so every sample open at the time loses the excluded work.

`call_proc_by_id_profile_children` is a running total used for self time. A closing sample takes
its children's time as the change in that total across its span, then sets the total to its
starting value plus its own inclusive time (set, not add). A child has already folded everything
below it into its own inclusive time, so each sample subtracts each direct child once and never a
grandchild twice. This relies on samples closing in the reverse order they opened. Every sample is
timed whatever token `begin` returns, so a token of `0` does not keep a call's time in its
caller's self time.

Time that comes out negative is clamped to `0` and counted in `profile_clamps` instead of hidden,
because it means the accounting is wrong (or, for self time, that samples did not close in order).

`ProfileSample` closes only if the `end` that was set when it opened is still set, so a profiler
set, cleared, or replaced during a call gets no `end` for that call.

## The sleep watch and naming the caller

auxtools resolves no counter for the sleep watch. The caller passes the address of a `u32` (dmeow
passes BYOND's pending nested proc count). The watch reports a rise across a call, not a nonzero
value: a frame that never runs the interpreter's post-call decrement (native code, for example)
leaves the count raised, and a nonzero test would report every later call under that frame. A call
that started while no watch on that counter was set is not checked, so setting the watch during a
call does not report a rise from `0`.

The caller named for a rise is the proc whose trampoline call is open around the frame making the
call. No such call is open when the frame entered before the observers were set, or when BYOND's
scheduler resumed it after `sleep`, which re-enters the interpreter directly. Then
`caller_from_current_frame` names the proc of `CURRENT_EXECUTION_CONTEXT` itself: the context's
parent would name the frame one level too high.

## The caller-reader bracket

`set_caller_reader_bracket` refuses an ID with no proc, so the bitmap it builds is never larger
than the proc table. It and `clear` zero the count of covered IDs before they replace or empty the
bitmap, and the trampoline tests the count before indexing, so the trampoline never reads freed
memory. `CallerReaderScope` copies `leave` when it runs `enter`, so a reader that replaces or
clears the bracket still finishes with the `leave` it entered with.

## Arming and clearing

Setting an observer (not clearing one) is refused with `HookFailure::NoWorld` when no world is
initialized, so nothing set survives into a world it was not set in (see
[state that ends with a world](0028-state-that-ends-with-a-world.md)), and with
`HookFailure::CallsBypassDetour` on Linux builds before `516.1664`, where an observer would see
only some calls with no error.

Clearing leaves the clock choice set: dmeow sets it once per process, so clearing it would make a
profiler set in the next world receive nanoseconds while converting cycles. The running totals and
clamp counters also stay, since they are only read as changes or as lifetime counts.

The profile and reader callbacks are `extern "C" fn` pointers that C++ calls directly, so the
per-call path has no Rust shim in between. The other two are Rust `fn`s that receive a `Byond`. A
panic in any of them aborts the process, because each runs under an `extern "C"` frame with no
`catch_unwind`, unlike a managed hook.

## Applies to

- `auxtools/src/hooks.cpp`: `call_proc_by_id_hook_trampoline`, `ProfileSample`, `CallingProcScope`,
  `SleepWatchSample`, `CallerReaderScope`, `profile_now`, `call_proc_by_id_profile_now`,
  `call_proc_by_id_current_caller`, `call_proc_by_id_profile_excluded`,
  `call_proc_by_id_profile_children`, `call_proc_by_id_profile_clamps`,
  `call_proc_by_id_profile_self_clamps`, `call_proc_by_id_calling_proc`,
  `call_proc_by_id_pending_nested`, `call_proc_by_id_caller_readers`,
  `call_proc_by_id_caller_reader_count`, `NO_CALLING_PROC`
- `auxtools/src/observers.rs`: `set_unhandled_call_observer`, `set_call_profiler`,
  `set_profile_clock_tsc`, `profile_clock_now`, `add_profile_excluded_ticks`, `profile_clamps`,
  `set_sleep_watch`, `SleepWatchSpan`, `caller_from_current_frame`, `set_caller_reader_bracket`,
  `armable`, `update_armed`, `clear`
- `auxtools/src/hooks.rs`: `call_proc_by_id_hook`, `clear_hooks`, `RawProcHook`
- `auxtools/src/lib.rs`: `PROC_CALL_WORK_PENDING`, `OBSERVERS_ARMED`, `set_observers_armed`
