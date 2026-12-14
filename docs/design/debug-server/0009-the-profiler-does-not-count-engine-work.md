# The profiler does not count engine work between instructions

Between DM instructions, BYOND runs engine work and schedules other procs. The profiler therefore
counts the time gap before an instruction only when its frame directly follows the previous one:
the same frame under [the offset `0` rule](0001-identify-frames-by-proc-instance-id.md), a frame
called by the previous one, a caller on the profiler's call trail (a return), or the previous
frame's parent (which counts a return whose call the trail did not record, such as after the trail
was cleared or past its `MOST_CALLS` limit).

For any other frame, the profiler treats the gap as engine work, does not count it, and clears the
call trail. A gap after a sleep instruction is never counted, even when execution resumes at once.

## Hook overhead baseline

`handle_instruction` reads the CPU time-stamp counter just after entry and just before exit, so
`ticks_since_last` already excludes the Rust instruction handler itself. Each timed interval still
includes the fixed cost of the detour boundary and BYOND's instruction dispatch.

`Profiler::floor` estimates that baseline directly from the recorded per-instruction `Counter`
values rather than keeping a separate sample table: it takes the lowest mean ticks per timed
interval across all counters with at least `FLOOR_HITS` timed intervals, and `Counter::took`
subtracts that floor from both own and callee timings (clamping negative results to zero). Calling
`stop` freezes the floor so subsequent totals and per-instruction queries agree.

Because only recorded counters participate, a filtered profile cannot calibrate from procs outside
its filter. When no recorded instruction reaches `FLOOR_HITS` timed intervals, `Profiler::floor`
falls back to `0.0` and reports unadjusted timings.

## Applies to

- `auxtools/src/instruction_hook.rs`: `handle_instruction`, `ticks_since_last`
- `debug_server/src/profiler.rs`: `Profiler::enter`, `Profiler::floor`, `Counter::took`,
  `FLOOR_HITS`, `MOST_CALLS`, the `followed` test
