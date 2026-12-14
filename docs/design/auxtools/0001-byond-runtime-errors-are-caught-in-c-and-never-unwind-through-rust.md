# Catching BYOND runtime errors in C++

BYOND raises DM runtime errors as C++ exceptions, and an exception unwinding into a Rust frame
terminates the process. Every call to a BYOND function that can raise a runtime error therefore goes
through a C++ wrapper in `funcs.cpp` that catches it and returns a status. Always add a wrapper for
a new BYOND function and never call a `*_byond` pointer directly from Rust. A dependent crate's own
wrappers follow the same rules (see
[dependent crates compile against auxtools' C++ headers](0032-dependent-crates-compile-against-auxtools-c-headers.md)).

BYOND functions also report their own failures as runtime errors, such as `call_datum_proc_by_name`
for an unknown proc or a `null` receiver, and on some builds `Byond_ReadPointer` when reading a
variable of a deleted object. When `runtime_intercepted` is set, `runtime_hook` throws so the
wrapper catches the error. When it is clear, `runtime_hook` runs the registered runtime-error hooks
and then BYOND's own `runtime`, so the error takes BYOND's normal path.

Every wrapper uses `RuntimeContext(true)` to turn errors into failed calls, except
`call_proc_by_id`, which uses `RuntimeContext(false)` so a runtime error in the called DM proc is
reported by BYOND as usual. Choose `RuntimeContext(false)` only when BYOND should handle the error
itself. Whenever `runtime_intercepted` is set, `call_proc_by_id_entry` routes through
`call_proc_by_id_hook_trampoline`, which resets to `RuntimeContext(false)` before running the hook
or the original proc. Without that reset, a DM runtime error in a proc called beneath an outer
`RuntimeContext(true)` wrapper would unwind into that wrapper instead of being reported by BYOND.

When a hook replaces a proc, `call_proc_by_id_hook_trampoline` does what BYOND's `exec_proc` would
do with the result: it calls the caller's callback if there is one, and if there is a callback or
the discard-result bit (`0x04`, `PROC_TYPE_DISCARD_RESULT`) is set, it releases the result and
returns `null`. BYOND calls `New()` with the discard-result bit set and never releases its result,
so without that release every hooked `New()` would leak one reference. This result handling stays in
C++ because the callback can raise a BYOND runtime error as a C++ exception, which must not unwind
through Rust.

For the same reason, the Linux `..()` detour (`call_parent_handler_hook`) is C++, so a runtime
error raised by `resolve_proc_by_name` unwinds through it back into BYOND's interpreter (see
[detouring the Linux `..()` handler](0029-detouring-the-linux-parent-call-handler.md)).

## Applies to

- `auxtools/src/hooks.cpp`: `runtime_hook`, `call_proc_by_id_hook_trampoline`,
  `PROC_TYPE_DISCARD_RESULT`, `call_parent_handler_hook`
- `auxtools/src/hooks.h`: `RuntimeContext`, `runtime_intercepted`, `clean`, `BYOND_TRY`,
  `BYOND_CATCH`
- `auxtools/src/raw_types/funcs.cpp`: the BYOND wrappers (in particular `call_proc_by_id`,
  `call_datum_proc_by_name`, and `read_pointer`)
- `auxtools/src/raw_types/funcs.rs`: the `*_byond` statics
- `auxtools/src/hooks.rs`: `call_proc_by_id_entry`
