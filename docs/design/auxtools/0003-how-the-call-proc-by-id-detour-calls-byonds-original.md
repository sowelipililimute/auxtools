# Calling BYOND's original `call_proc_by_id` from the detour

The `call_proc_by_id` detour runs on every DM proc call, so `call_proc_by_id_entry` is a naked
assembly fast path.

## Linux stack layout and register preservation

Linux `call_proc_by_id` is `cdecl` without `regparm`: twelve argument dwords on the stack, starting
with a hidden 4-byte return buffer that the function pops itself (`retn 4`), leaving its address in
`EAX`. Windows has no hidden buffer, so the proc ID sits at `[esp+0x14]` on Linux and `[esp+0x10]`
on Windows.

Linux BYOND's `call_proc_by_id` omits `PushCacheKey` from its stack count, so expressions such as
`L[k] ||= f(args.Copy())` overrun the stack and clobber the caller's saved `EBX`, `ESI`, `EDI`, and
`EBP`. Windows BYOND preserves its callee-saved registers. On Linux, both callers of the original
(the Rust fast path and `call_keeping_registers` in `hooks.cpp`) must therefore save and restore
those four registers, because dropping either brings the clobbering back. Both keep the stack
16-byte aligned at the call and add back 56 bytes (not 60) afterward because the original pops its
hidden return buffer.

## Hook table storage and the thread

The hook table lives in a `ByondStatic` static rather than a `thread_local!` (see
[the `Byond` token and `ByondCell`](0027-the-byond-token.md) for why, and
[raw proc hooks](0026-raw-proc-hooks.md) for the table layout and `HOOKED_LOW_WORDS` counting).

Functions that modify the table take a [`Byond`](0027-the-byond-token.md) or a `Proc` to prove
BYOND's thread. On the per-call path, the detour instead obtains a token through
`Byond::entered_by_byond`, which checks only that auxtools is initialized, since BYOND invokes the
detour only on its own thread and a thread check would penalize every proc call. Because
`init_on_world_load` runs on the injecting thread without recording a thread, `entered_by_byond`
records the current thread if none is stored yet, letting the first proc call of a world-load
initialization record BYOND's thread.

## Applies to

- `auxtools/src/hooks.rs`: `call_proc_by_id_entry`, `PROC_ID_ARGUMENT`, `HOOKED_LOW_WORDS`,
  `PROC_HOOKS`, `hook_path`, `unhook_path`, `Proc::hook`, `Proc::hook_raw`, `Proc::unhook`,
  `Proc::is_hooked`, `clear_hooks`, `call_proc_by_id_hook`
- `auxtools/src/byond.rs`: `Byond::entered_by_byond`
- `auxtools/src/lib.rs`: `init_with`, `init_on_world_load`
- `auxtools/src/hooks.cpp`: `call_keeping_registers`, `call_original`, `CallProcById_Ptr`
