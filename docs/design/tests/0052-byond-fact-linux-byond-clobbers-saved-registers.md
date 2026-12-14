# Linux BYOND overruns its stack and clobbers saved registers

On Linux, BYOND's `call_proc_by_id` can overrun its stack and clobber saved registers, crashing
DreamDaemon even without auxtools (see
[how the `call_proc_by_id` detour calls BYOND's original](../auxtools/0003-how-the-call-proc-by-id-detour-calls-byonds-original.md)
for the cause and how auxtools saves the registers).

The debug host reproduces this overrun: `overrun()` calls `/datum/overrun/proc/calls`, which calls
`stored()`, where `src.items["b"] ||= overrun_args((args.Copy() + null), ...)` triggers it. Do not
simplify `stored()` or `calls`, because a simpler form can stop overrunning and let the check pass
without checking anything.

The check runs only on Unix, because on Windows BYOND checks its stack after the proc and terminates
the world itself with exception `c0000409`.

## Applies to

- `tests/debug_test_host/debug_test_host.dm`: `/datum/overrun`, `overrun`
- `tests/debug_test/src/main.rs`: `overrun()` check
