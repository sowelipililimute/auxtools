# Raw proc hooks

A raw hook (`Proc::hook_raw`) runs in place of a DM proc with BYOND's raw call arguments instead of
`Value`s. Raw hooks and `#[hook]` hooks share one table and one detour, and each proc ID has at most
one hook of either kind.

## One table indexed by proc ID

`PROC_HOOKS` is a `Vec` indexed by proc ID holding `Hook::Managed` or `Hook::Raw`. Every call to a
hooked proc looks up its entry, and a library with raw hooks on many procs pays that lookup on every
one of those calls, so the table is indexed directly instead of hashed (proc IDs come from `Proc`
and are dense). `hook_by_id` refuses an occupied entry with `HookFailure::AlreadyHooked`, so
neither kind can shadow the other.

Dispatch clones the entry and drops the table borrow before running the hook (see
[running proc hooks and per-call work without holding locks](0004-proc-hooks-and-per-call-work-run-without-holding-a-borrow-or-lock.md)),
so a hook can unhook itself while it runs. `hook_failed` takes a managed hook's `HookPath` from that
clone, so a managed hook that unhooks itself and then fails still reports its path. The path is an
`Rc<str>` so the clone costs a reference count increment rather than a string copy.

## Counting hooks in `HOOKED_LOW_WORDS`

The assembly entry skips the trampoline for a proc ID whose low 16 bits have a zero count (see
[calling BYOND's original `call_proc_by_id` from the detour](0003-how-the-call-proc-by-id-detour-calls-byonds-original.md)).
Installing a hook adds 1, saturating at 255, only when an entry goes from empty to occupied.
Unhooking subtracts 1 only when an entry was removed, and never from 255, because a saturated count
no longer says how many hooks share the slot. A count that is too low makes the entry skip the
trampoline, so a hook on another proc ID with the same low 16 bits stops running without any error.
A count stuck at 255 only sends that slot's calls down the slow path.

## Answers and argument ownership

Only an answer of `1` counts as handled and makes `call_proc_by_id_hook_trampoline` read the result.
`call_proc_by_id_hook` passes `2` through to mean the hook already did part of the call's work
before BYOND runs the DM code with the original arguments, and turns any other answer into `0`. A
`2` keeps the call's profile sample running as a hooked call and skips the unhandled call observer,
while `0` restarts the sample and runs that observer (see [every-call observers](0033-every-call-observers.md)).

A raw hook that answers `1` releases each argument once itself, the same as BYOND's own
`call_proc_by_id` consumes its arguments, and auxtools releases none of them (see
[reference ownership across auxtools and BYOND calls](0006-who-holds-the-references-when-auxtools-and-byond-call-each-other.md)).
The release is the hook's job so that it can order the release against its own bookkeeping: a
profiler can close a proc's timing zone after the release, so freeing an argument's last reference,
and any `Del()` that sets off, is billed to the callee. auxtools does not catch panics in a raw hook.

A call with the arglist bit (`0x08`) set in `proc_type` arrives with the list `arglist()` was given
instead of the expanded arguments, because BYOND expands it in the callee's frame setup, which a raw
hook replaces (measured on Windows `516.1669`). auxtools passes such calls to the raw hook unchanged,
so a hook that can expand the list keeps the call. That the hook sees the bit is checked on Windows
`516.1687` and `515.1647` and Linux `516.1687`.

## Where raw hooks do not run

On Linux builds before `516.1664` (`calls_bypass_detour`), calls do not reach the detour and hooks
run from `proc_starting` (see
[running proc hooks from the instruction hook when calls bypass the detour](0005-hooks-run-from-the-instruction-hook-where-proc-calls-bypass-the-detour.md)).
There the frame already exists and owns the arguments, so a raw hook releasing them would release
them twice. `Proc::hook_raw` refuses those builds with `HookFailure::CallsBypassDetour`, and
`proc_starting` runs managed hooks only.

On Linux builds from `516.1664`, an interpreted `..()` reaches raw hooks through a second detour, on
BYOND's `..()` handler (see
[detouring the Linux `..()` handler](0029-detouring-the-linux-parent-call-handler.md)).

## Applies to

- `auxtools/src/hooks.rs`: `Hook`, `PROC_HOOKS`, `HOOKED_LOW_WORDS`, `mark_low_word`,
  `unmark_low_word`, `hook_by_id`, `unhook_by_id`, `Proc::hook_raw`, `clear_hooks`,
  `calls_bypass_detour`, `call_proc_by_id_hook`, `hook_failed`
- `auxtools/src/hooks.cpp`: `call_proc_by_id_hook_trampoline`
