# Identifying frames by BYOND proc instance ID

Memory addresses cannot identify a call frame across pauses, steps, data breakpoint checks, or
profiler samples. BYOND reuses freed execution context addresses and proc instance memory for later
calls, so a new call can get the exact address of an earlier one. Running frames live on the native
stack, and when a proc first sleeps BYOND moves its frame to a new heap block, changing both its
context address and its proc instance address even though it is still the same call.

BYOND stores a proc instance's ID inside the instance (in the field auxtools calls `argslist_idx`).
That ID survives the first sleep, while a `spawn` copy of a call gets a different ID.

## Frame IDs, threads, and sleeping stacks

Because the protocol's frame IDs are plain integers, the frame kind is encoded in the numeric
range: below `EVAL_FRAMES` for ordinary running-stack depths (innermost first), `EVAL_FRAMES` to
below `SLEEPING_FRAMES` for evaluation runtime inspection frames, and at or above `SLEEPING_FRAMES`
for sleeping frames. Inspection variable references similarly use a disjoint positive range starting
at `EVAL_VARS_BASE`, so references from an evaluation stop are rejected once the outer pause is
restored and outer references are rejected during inspection. A stack's thread ID comes from its
outermost proc instance's BYOND ID, skipping frames of the launcher's spawn helpers when finding
that frame, and thread `0` is the running stack.

Evaluations can end sleeping procs and create new ones, shifting other procs' positions in BYOND's
sleep queue, and deleting the `src` of a sleeping proc also moves the sleeping procs in memory,
though BYOND does not end that proc until it wakes, if at all. A `SleepingFrame` therefore records
its stack's thread ID, its depth, and its proc instance address, never its queue position, so its
frame ID stays valid while it sleeps even when evaluations change the queue.

BYOND stores sleeping stacks in reverse order (see
[reading call stacks](../auxtools/0013-reading-call-stacks-frame-order-and-local-names.md)), so the
`next_context` link points to the caller on a running stack and to the callee on a sleeping stack.
`get_proc_ctx` walks it to reach the innermost frame and its caller, and any code walking
`next_context` must know which kind of stack it is on.

## Data breakpoints, profiler frames, and the offset 0 rule

A data breakpoint on a local variable, an argument, or `.` records the proc instance ID and the
proc ID, not an address. It ends when the instance's proc differs from the recorded one or when the
context starts a new call.

A context at offset `0` is either a new call that reused the old context address or the same call
after jumping back to its start. It continues the same call only if the last instruction it ran
could jump (`can_jump`). Because `starts_call` is valid only until the stepper records the current
instruction, callers in the instruction hook must ask it before that point.

A profiler `Frame` pairs the context address with the proc instance address so a later call reusing
a freed context address does not match, and the profiler applies the same offset `0` rule.

## Applies to

- `debug_server/src/server/pause.rs`: `EVAL_FRAMES`, `SLEEPING_FRAMES`, `EVAL_VARS_BASE`,
  `SleepingFrame`, `State::active_frame_id`, `State::active_frame_depth`, `State::get_ref`,
  `State::get_variables`, `State::sleeping_frame_id`, `thread_of`, `shown`
- `debug_server/src/instruction_hooking.rs`: `get_proc_ctx`, `starts_call`, `Stepper::last_frame`
- `debug_server/src/server/watches.rs`: `Place::Slot`, `instance_id`, `watched_changes`
- `debug_server/src/profiler.rs`: `Frame`, `can_jump`, the `followed` test
- `auxtools/src/debug.rs`: `CallStacks::from_context`
