# Unnamed initializer procs and global init

DreamMaker generates procs without paths for global and static initializers, `in` lists, and type
variable initializers, emitting the global init proc after type init and `in` list procs so unnamed
procs numbered after it come from hot reloads. The global init proc's code runs through every file
that declares a global with a computed initializer, so its line records name several files and a
breakpoint on a global initializer in any file is found in that one proc. At world load, BYOND names
type initializers `/TYPE/proc/(init)` after its initial scan (so a proc read early can be unnamed
and get a name later) and names map instance init procs `TYPE/proc/(map_init)`. In some codebases,
map areas initialize before global init runs.

## Naming and identifying unnamed procs

- A cached proc with no path is read again by ID before being treated as unnamed, and the journal
  does not cache a frame whose proc still has a placeholder name starting with `(`.
- An unnamed proc in BYOND's `in` list table is shown with its index in that table as the override
  number.
- Global init is the highest-numbered proc without a path that is neither an `in` list nor added by
  a reload. Naming unnamed procs relies on BYOND having named type init procs by then, and a reload
  that replaces global init also checks every type's init proc and refuses a candidate that is one
  of them.
- A prefab init proc added by a hot reload gets the path `TYPE/proc/(map_init)`, matching what BYOND
  assigns at world load.

## Reloading global init

A changed global init applies only while the world is starting and its resources have not loaded:

- With no global init proc, the new initializer runs at once through the evaluation stub.
- If global init is on the running stack and is not the starting call, it has already run and the
  reload warns that a rebuild is needed. Another start proc on the stack does not count, because map
  areas can initialize before global init.
- Otherwise, the global init proc gets the new code, and if it is the starting call, startup runs
  it.

Outside that window, the reload warns that global initialization has already run. A reload that
replaces global init drops the separate initializers of its new variables.

## Applies to

- `debug_server/src/unnamed.rs`: `proc_ref`, `UnnamedProcKinds`, `IN_LIST`, `OTHER`
- `debug_server/src/server/journaling.rs`: `journal_stack`
- `debug_server/src/hot_reload.rs`: `StagedInstances::find_or_add`, `prepare_global_init`,
  `global_init_proc`
