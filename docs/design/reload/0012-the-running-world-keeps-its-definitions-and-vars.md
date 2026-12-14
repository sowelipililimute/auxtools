# Definition order and retained procs and variables in the running world

A running world keeps removed proc and variable definitions allocated because running frames,
sleeping frames, and old call sites can still use them (see
[staging hot reload changes](../debug-server/0025-a-reload-never-frees-code-that-may-still-run.md)).
It also preserves the relative order of existing proc definitions.

- **Definition order:** DreamMaker places a proc's declaration at the type's first declaration of
  that kind (see
  [proc definition order](../compiler/0027-proc-names-references-and-definition-order.md)). Any edit
  that reorders a proc's existing definitions is refused (`DefinitionOrderChanged`), because a fresh
  build would run them in a different order than the running world. Insertions and removals keep
  source order, and the world renumbers overrides after applying the plan.
- **Removed type procs:** A removed or renamed type proc is unlinked from the type's proc lists,
  from the name maps of the type and its subtypes, and from `..()` chains so calls reach the
  definition it overrode. Its entry stays allocated for calls still running it.
- **Removed global and `/world` procs:** A removed global proc or non-verb `/world` proc keeps its
  entry and leaves override numbering. A removed `/world` proc also leaves the world's proc name map
  so new code does not reach it. BYOND finds global procs by name, while code holding a direct
  reference (such as `call(/proc/name)()`) keeps running the definition it refers to. After a reload
  removes a global proc, calls by name no longer find it, while direct references run its old code
  until the world restarts. The adapter reports such a proc (`RemovedProcRetained`) as removed from
  source but still reachable by direct reference, not as deleted.
- **Unlinked procs in debugger queries:** Completion and member lists skip procs whose path no
  longer links to them. A breakpoint in a proc that its path and override index no longer find (a
  removed global proc, or any proc a reload unlinked) is listed with `PlacedBreakpoint::unlinked`
  set, and its `at` field can name the proc that now has that path.
- **Removed variables:** Because a running build may be older than the old snapshot, a variable from
  the old snapshot may not exist in the world, and only the world knows. Removed type variables are
  listed in `RemovedVar` and queried, never changed: the world warns whether it keeps the variable
  until a rebuild or does not have it, and the launcher drops `RemovedVarRetained` from its own
  warnings to leave that warning to the world's response. A removed global only gets
  `RemovedGlobalRetained`. A later reload adding a type variable with a retained name reuses the old
  declaration and warns that existing static values do not change, refusing if the `static`,
  `const`, or `tmp` flags differ.

## Applies to

- `dmasm/reload/src/reload.rs`: `RemovedProc`, `RemovedVar`, `definition_retained`, `var_retained`,
  definition checks in `compare_types`
- `debug_server/src/hot_reload.rs`: `prepare_removal`, `prepare_new_var`, `renumber`, `world_lacks`
- `debug_server/src/server/values.rs`: `each_proc`
- `debug_server/src/server/breakpoints.rs`: `handle_breakpoints`
- `auxtools-protocol/src/messages.rs`: `PlacedBreakpoint::unlinked`
- `auxtools-cli/src/adapter.rs`: `Adapter::reload`
- `auxtools-cli/src/code.rs`: `Code::reload`
