# Running proc hooks from the instruction hook when calls bypass the detour

On Linux BYOND builds before `516.1664`, GCC inlined the interpreter's proc calls so they never
reach the `call_proc_by_id` detour. On those builds (`calls_bypass_detour`), auxtools installs the
instruction hook at initialization and dispatches proc hooks when a frame starts (when its bytecode
offset is zero). From `516.1664` proc calls reach the detour and the instruction hook is not used
for hooks; only BYOND's `..()` handler still has an inlined copy of `call_proc_by_id`, and auxtools
detours that handler instead (see
[detouring the Linux `..()` handler](0029-detouring-the-linux-parent-call-handler.md)).

When a hook runs, `proc_starting` puts its result in the frame's `.`, points the frame at
`RETURN_DOT` (a one-word buffer holding the `End` opcode, `0x00`), and sets the offset to zero so
the frame returns `.` without running its own bytecode. Because the redirected frame is again at
offset zero and looks like it is starting, `proc_starting` must return immediately if the frame
already points at `RETURN_DOT`, or the hook would run twice.

Only hooks installed with `#[hook]`, `Byond::hook`, or `Proc::hook` run here. Raw hooks are
refused on these builds, for the reason in [raw proc hooks](0026-raw-proc-hooks.md).

For reference ownership in this path, see
[reference ownership across auxtools and BYOND calls](0006-who-holds-the-references-when-auxtools-and-byond-call-each-other.md).

## Applies to

- `auxtools/src/hooks.rs`: `calls_bypass_detour`, `RETURN_DOT`, `proc_starting`
- `auxtools/src/instruction_hook.rs`: `init`, `handle_instruction`, `instruction_first`, the
  `first_stub_*` stubs
