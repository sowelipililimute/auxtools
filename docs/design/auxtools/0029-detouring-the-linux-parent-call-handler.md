# Detouring the Linux `..()` handler

On Linux BYOND builds from `516.1664` (`LINUX_CALLS_REACH_DETOUR`), GCC inlined a copy of
`call_proc_by_id` into BYOND's `..()` handler (`call_parent_handler`), so an interpreted `..()`
skips the `call_proc_by_id` detour and hooks on the parent do not run. auxtools therefore detours
`call_parent_handler` on those builds. Windows calls `call_proc_by_id` from its handler (checked on
`516.1687`). Below `516.1664` the detour is not installed, because hooks run from `proc_starting`,
which also catches parents reached through `..()` (see
[running proc hooks from the instruction hook when calls bypass the detour](0005-hooks-run-from-the-instruction-hook-where-proc-calls-bypass-the-detour.md)).

`call_parent_handler_hook` picks the parent the way BYOND's handler does: the calling proc's next
override, or a lookup by name with `resolve_proc_by_name` when the calling frame was entered by name
(such as `call(obj, "f")()`). The lookup by name skips one more override per level, which is why it
passes the frame's override depth plus one.

When there is no DM parent, the hook forwards the call to BYOND's original handler, keeping BYOND's
own handling of a parentless `..()` and letting it release the arguments. For a DM parent, it calls
`call_proc_by_id` at its patched entry rather than its trampoline, so the call takes the same path
as any other proc call, including the fast path when nothing is hooked (see
[calling BYOND's original `call_proc_by_id` from the detour](0003-how-the-call-proc-by-id-detour-calls-byonds-original.md)).
Argument references pass on as BYOND's handler passes them (see
[reference ownership across auxtools and BYOND calls](0006-who-holds-the-references-when-auxtools-and-byond-call-each-other.md)).

The `call_parent_handler` recipe matches its own start, and `resolve_proc_by_name` is the first call
in `call_datum_proc_by_name` (both checked on every Linux build from `516.1664` to `516.1689`).

## Applies to

- `auxtools/src/hooks.cpp`: `call_parent_handler_hook`, `ParentCallFrame`, `ParentCallEntry`,
  `NO_PARENT`, `PROC_TYPE_BY_NAME`, `PARENT_PROC_TYPE_MASK`, `call_parent_handler_byond`,
  `resolve_proc_by_name_byond`, `call_parent_handler_original`
- `auxtools/src/hooks.rs`: `init`, `shutdown`, `Detours`, `call_parent_handler_byond`,
  `resolve_proc_by_name_byond`
- `auxtools/src/registry/builds.rs`: `LINUX_CALLS_REACH_DETOUR`
- `auxtools/src/registry/linux.rs`: the `call_parent_handler` and `resolve_proc_by_name` recipes
- `auxtools/src/symbols.rs`: `resolve_full`
