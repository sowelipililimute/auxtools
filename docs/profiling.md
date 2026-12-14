# Instruction profiling

auxtools includes an instruction profiler that measures DM execution time by proc, source line, and
bytecode instruction. Run it from the command line with `auxtools profile` or from VS Code (see
[Instruction profiling](../editors/vscode/README.md#instruction-profiling) in the extension README,
and [README.md](../README.md) for installation).

A profile ends and its data is lost if the world reboots or the client that started it disconnects.

## Profiling from the command line

```sh
auxtools profile --for 10                       # top slowest procs and source lines
auxtools profile /mob/living/proc/Life --for 10  # instruction breakdown for one proc
auxtools profile --for 10 --html profile.html   # standalone interactive HTML report
```

Without `--for`, profiling runs until you press `Ctrl+C`. Omit proc paths to rank the top `--top N`
(default `40`) slowest procs and lines, or pass one or more `/PATH[#N]` proc paths to print
instruction-level listings grouped by source line (hit count, share of self time, nanoseconds per
hit, and callee time per hit). Pass `--json` for structured output or `--html FILE` for a
self-contained interactive report.

## How timings are measured

An instruction's self time runs until the next instruction begins, including BYOND's internal work
for that instruction (such as copying a list or freeing locals). For a call instruction, self time
covers only entering the proc, while execution inside the callee is reported separately as callee
time. Sleeping and engine work between DM runs are excluded.

Timings are adjusted against a hook-overhead baseline estimated from the lowest average time among
frequently executed instructions in the profile. In a short or narrowly filtered profile where no
profiled instruction runs enough times to establish a baseline, the baseline is `0` and timings are
reported unadjusted.
