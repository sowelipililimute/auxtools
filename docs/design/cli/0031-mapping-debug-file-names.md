# DreamMaker debug file names and local path mapping

DreamMaker's `DbgFile` records name source files from their include chains rather than their
project-relative paths, while `__FILE__` uses project-relative paths. Both dmasm and the debug
adapter compute and match these names to agree with DreamMaker.

## Naming rules and shared names

On Windows and Linux in BYOND 515 and 516, DreamMaker assigns `DbgFile` names as follows:

- A file included from a `.dme` uses its literal include path with forward slashes (for example,
  `_std/__std.dme` including `tgs.dm` names `_std/tgs.dm` as `tgs.dm`, and
  `#include "..\testing\testing.dm"` in `game/world.dme` gives `../testing/testing.dm`).
- A file included from a `.dm` uses the including file's debug-name directory plus the include
  path, keeping `..` unnormalized (`deep/../b.dm`).
- The root `.dme` uses its absolute build-time path, which may not exist on the current machine.

Because `__FILE__` gives project-relative paths, dmasm keeps a separate debug name and project path
for each file. One implementation (`debug_files::names`) computes these names for both the reload
snapshot (so reloaded code names files the same way DreamMaker did and the debugger sees the same
names in old and reloaded code) and the adapter (`WorldFiles::read`, to map names to paths).

Two included files can get the same debug name, and the world holds nothing else to tell their code
apart (for example, `map.dm` included by the root `.dme` and `_std/map.dm` included as `map.dm` by
`_std/__std.dme` are both `map.dm`).

## Matching and mapping

The debug server and its clients share `file_names::matching`. An exact match ignoring case and
slash direction comes first, and only when none exists does suffix matching at `/` apply, in either
direction. More than one distinct suffix match (ignoring case and slash) is ambiguous and matches
nothing. To keep the wire format compatible with 4.0.0 launchers and worlds, an unmatched `Locate`
returns no instructions rather than a new protocol error. A client that gets nothing requests
`Files` and runs `file_names::matching` to report why (no line numbers, an ambiguous name, or no
code at that line).

- **`WorldFiles::path` (debug name to local path):** Normalizes the result lexically so an editor
  opens the same document a user opens by hand and breakpoints come back under a path
  `WorldFiles::name` handles. A name missing from the include list is joined to the project
  directory, and if that file does not exist, the include list is re-read only when older than
  `STALE`. An absolute name is kept, unless it does not exist locally and its file name equals the
  project `.dme`'s, in which case the local `.dme` is used.
- **`WorldFiles::name` (local path to debug name):** Turns a file outside the project directory
  into a project-relative path with leading `..` (`relative_to`), because suffix matching cannot
  connect an absolute path to a `../...` name. The include list's path-to-name map holds every
  included file, including those whose name equals their path. With no include-list entry, the
  relative path is sent with forward slashes. The original path is sent only when either path is
  not absolute, or when the two paths share no root (such as different Windows drives).

## Refusing shared names

Two include-list paths are different files only when both the paths and their canonical paths
differ, so a symlink or different-case spelling of one file is not shared. The adapter refuses
shared names because the debug server would apply a breakpoint to all of those files and a frame
cannot be attributed to one of them. The refusal applies whenever any candidate from
`file_names::matching` is shared, even when the match is ambiguous, because the include list holds
code-less files (defines only) unknown to the debug server, so a lookup ambiguous against the
include list can be unique in the debug server. Breakpoints there stay unverified, and frames,
logpoint output, and runtime error locations get the debug name with no path.

Finding a shared name does not re-read the include list, because the running world keeps the names
it was built with and can still hold both files' code under the old name after the `.dme` is
edited. Instead, the adapter clears the cached list (`WorldFiles::forget`) on every reconnection
after a session's first connection, because a reboot reloads a possibly rebuilt `.dmb`.
Reconnection re-applies breakpoints, so earlier refusals can verify.

## CLI file locations

`Place` parses a location ending in `:LINE` as a file and line before treating a leading `/` or `(`
as a proc path, so absolute Linux paths are not taken for procs. A proc path cannot end in `:LINE`
because a definition index uses `#N` and the only proc name with a colon is `operator:=`.
`World::name_in_world` takes the `.dme` beside the world's `.dmb` (from `WorldInfo`) and reuses
`WorldFiles::name`. A shared name fails, and an ambiguous name fails listing the candidates.

## Applies to

- `dmasm/reload/src/debug_files.rs`: `names`, `normalize`
- `dmasm/reload/src/reload.rs`: `Snapshot::debug_names`, `debug_file_name`
- `auxtools-protocol/src/file_names.rs`: `matching`, `normalized`, `Ambiguous`
- `debug_server/src/server/code.rs`: `procs_in`
- `auxtools-cli/src/client/ops.rs`: `Operations`, `unplaced`, `Unplaced`
- `auxtools-cli/src/adapter/files.rs`: `WorldFiles`, `WorldFiles::read`, `WorldFiles::path`,
  `WorldFiles::name`, `WorldFiles::forget`, `Shared`, `relative_to`, `same_file`, `STALE`
- `auxtools-cli/src/adapter.rs`: `source_named`, `apply_breakpoints`
- `auxtools-cli/src/adapter/lifecycle.rs`: `connected`
- `auxtools-cli/src/cli.rs`: `Place`, `World::name_in_world`, `nowhere`
