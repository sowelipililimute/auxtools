# Order of a reload plan and of its apply step

A reload plan's parts depend on one another: a change to a type needs the type to exist, a default
on a subtype needs the variable declared first, and a replacement proc definition must not sit
beside the definition it replaces. Both the producer (`dmasm-reload`) and the receiver (the debug
server) keep a fixed order as a cross-crate contract, so changing the order on only one side breaks
it.

In the plan as produced and prepared (`prepare`):

- `new_types` and `reparented` list parents first.
- Removed definitions of type procs are unlinked before replacement definitions are added.
- `new_vars` comes before `redeclared`, and both come before defaults on subtypes that inherit them.
- `builtin_inherited` follows `builtin_defaults`.

In `apply`, the debug server runs changes in this order: parent changes, unlinking removed procs,
linking new procs (only once every new proc has its entry) and setting new type init procs,
renumbering overrides, installing new code and restoring breakpoints, renames, and then settings,
type fields, built-in variables, appearances, and static values. Computed initializers run last,
because they run DM code that may use any proc, variable, or type the reload adds. When the world's
starting call is the global init proc, it is made to run the new code, while a global init that must
run now and each new variable's initializer run through `/proc/auxtools_expr_stub` (see
[unnamed initializer procs and global init](../debug-server/0043-unnamed-initializer-procs-and-global-init.md)
for when a changed global init applies at all).

Two other rules govern a `Plan`. `ProcReload::nodes` always carries `DbgFile` and `DbgLine`, whereas
DreamMaker emits them only in `DEBUG` builds, so the receiver decides whether to keep them (see
[reading and preserving `DbgFile` and `DbgLine` instructions](../debug-server/0006-how-dbgfile-and-dbgline-are-read-and-kept.md)).
`Plan::len` counts only changes applied to the world and excludes removed variables, because the
world is only asked whether it has them (see
[definition order and retained procs and variables](0012-the-running-world-keeps-its-definitions-and-vars.md)),
so a plan holding only removed variables is empty.

## Applies to

- `dmasm/reload/src/reload.rs`: `Plan`, `Plan::len`, `ProcReload`
- `debug_server/src/hot_reload.rs`: `apply`, `prepare`
