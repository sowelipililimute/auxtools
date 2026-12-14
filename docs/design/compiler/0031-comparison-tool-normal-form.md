# Normalizing bytecode in the DreamMaker comparison tool

The comparison tool compiles each case with DreamMaker and dmasm and compares output proc by proc.
Identical words are an exact match. Otherwise, both sides are disassembled and deliberate,
behavior-preserving differences are rewritten to one normal form before comparing.

## Normalization rules

A rewrite in `normalize` suppresses a whole class of differences across every case, so it may cover
only behavior-preserving differences. Cases that differ on purpose for other reasons belong in the
known-differences list, and the tool reports a listed case that matches after all or has no such
proc. Only a completed comparison can establish a known difference. Normalizing a partial
disassembly could hide a change after the last readable instruction.

`normalize` applies four rewrites:

- `DbgFile` and `DbgLine` are dropped, so debug lines count only for an exact match.
- Omitted cache loads are expanded on both sides using
  [DreamMaker's cache tracking rules](0001-track-the-cache-as-dreammaker-does.md) at labels,
  recording the expanded step count per instruction so cache-reuse differences are still reported.
- `static_proc(P)` and `static_verb(P)` become calls by name. DreamMaker emits the static form only
  when the callee is already compiled (depending on parse order), and both forms look up by name.
- Each global variable is named with its slot, because several globals can share a name (see
  [identifying proc statics](0005-proc-statics-and-proc-path.md)).

`value_to_string_data` never answers "unknown", which would stop the disassembler. Any value it
cannot name is rendered as `<what#number>`, unequal to every real name.

## Resolving global slots

dmasm's code refers to each global by name, so the tool must assign it the slot DreamMaker chose,
but no table in the `.dmb` distinguishes a global from a static of the same name (see
[the global variable list](../auxtools/0016-the-global-value-table-holds-defaults-and-the-global-var-list-stays-sorted.md)).
Before assembling, the tool pairs each proc's reads of a name in dmasm's code one-to-one in order
with DreamMaker's whenever both sides read the name the same number of times and each scope pairs
with a single slot. A global takes the slot that every such proc pairs it with, and a proc static
never takes a slot paired with the global. An incomplete disassembly cannot establish the read
count, so it contributes no slots. If the procs disagree or none pairs, the tool falls back to the
first variable of that name that no type declares.

## Building cases and the fuzz harness

DreamMaker builds each case through `world.dme` including `case.dm` (see
[debug file naming](0009-debug-file-names.md)). For dmasm, the tool parses through `dmasm.dme`,
which undefines `SPACEMAN_DMM`, sets `DM_VERSION` and `DM_BUILD` to the DreamMaker build, and
includes `case.dm` so line numbers match DreamMaker's build rather than shifting from prepended
defines.

The assembler looks up strings in DreamMaker's `.dmb`. When DreamMaker folds away a literal
that dmasm needs at run time, the case must keep the string in the table through another use,
such as the global initializer in the [HSV case for `rgb2num()`](0014-colour-folding.md).

In the fuzz harness, an `alist`'s iteration order follows its keys' string IDs, which differ
between a reloaded world and a fresh build, so `fz_show` sorts an `alist`'s parts before printing.

## Applies to

- `dmasm/compiler/examples/compare_dreammaker/compare.rs`: `judge`, `record_verdict`, `normalize`,
  `canonical`, `compare`
- `dmasm/compiler/examples/compare_dreammaker/env.rs`: `value_to_string_data`,
  `Assemble::learn_globals`, `Assemble::set_proc_globals`, `Assemble::get_global_index`,
  `globals_read_alike`
- `dmasm/compiler/examples/compare_dreammaker/main.rs`: `run_case`
- `dmasm/compiler/tests/byond_versions.rs`: `rgb2num_of_a_constant_colour`
- `dmasm/compiler/tests/dreammaker/snippets-byond_versions.dm`: `colour_literal`
- `dmasm/compiler/tests/dreammaker/fuzz-harness.dm`: `fz_show`
