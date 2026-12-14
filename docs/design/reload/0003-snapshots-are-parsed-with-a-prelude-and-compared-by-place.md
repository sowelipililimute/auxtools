# Parsing snapshots with a prelude and detecting moved code

Codebases define linter-only items under `SPACEMAN_DMM` and branch on `DM_VERSION` and `DM_BUILD`.
Before parsing, `Snapshot::parse` pushes a synthetic `PRELUDE` file that undefines `SPACEMAN_DMM`,
sets `DM_VERSION` and `DM_BUILD` to the target BYOND version, and adds the caller's defines. That
makes conditional compilation follow the target build rather than SpacemanDMM's defaults while
keeping the `.dme`'s on-disk line numbers.

Because the prelude undefines `SPACEMAN_DMM`, built-in variable redeclarations written under
`#ifdef SPACEMAN_DMM` for dreamchecker never reach the parser here. The parser still allows
redeclaring built-in variables for SpacemanDMM tools that keep that define, so hot reload enforces
the restriction itself and rejects any newly added redeclaration of a built-in variable.

## Line moves and source locations

Bytecode records each statement's source line, and a proc body's lines can shift while its header
stays put (for example, when a line is added in a comment or an excluded `#if` branch). Unchanged
bodies in reloaded files, and in the files `diff` is told changed, are therefore compiled with the
old code before the new definitions go in, and line moves come from comparing the two.

SpacemanDMM numbers files in the order it reads them, so inserting an `#include` renumbers every
later file without moving any source. Locations are compared by file path, line, and column through
`Snapshot::place`, never by SpacemanDMM's file ID, or a single new include would make every default
in later files look moved or changed.

A default counts as moved when any of its locations changes: its own location (the file and line
that compiled `type::var` reads record) or the location of any part of its expression. SpacemanDMM's
expression equality ignores source locations, so `same_default` compares locations separately
(`default_locations`) and treats defaults as equal only when folded value, expression, and every
location match. The same comparison decides inherited defaults after a parent change
(`inherited_changes`).

## Moved defaults in incremental reloads

An incremental reload leaves the snapshot unchanged until the world applies it:
`Snapshot::reload_files` holds the new default locations and new proc code only while compiling, and
`Snapshot::keep`, called after the world applies the reload, makes them permanent so later compiles
record the new lines. The snapshot also remembers each moved default's build-time location, and
`Snapshot::clear_patches` restores those locations on reboot when the world runs the `.dmb`'s code
again.

To find readers of a moved default (`Snapshot::default_readers`), defaults with no expression are
skipped because compiled code never records their location. Candidate procs that read the variable
with `::` or reach it
[through other defaults' `type::var`](0008-a-changed-default-recompiles-only-type-var-readers.md)
are kept when their compiled code records any of the default's old lines, matched by line number
alone in any file because the compiler can record a default's lines under the reading proc's own
file. Incremental reloads and full parses decide each such reader with `reader_change`, so both
produce the same plan.

## Applies to

- `dmasm/reload/src/reload.rs`: `Snapshot::parse` (the `PRELUDE` file), `Snapshot::reload_files`,
  `Snapshot::keep`, `Snapshot::clear_patches`, `Snapshot::place`, default comparison in
  `compare_types`, `default_locations`, `same_default`, `Snapshot::default_readers`, `reader_change`
- `dmasm/reload/src/reload_reparent.rs`: `inherited_changes`
