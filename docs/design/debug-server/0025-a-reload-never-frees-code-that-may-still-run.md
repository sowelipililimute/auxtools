# Staging hot reload changes and preserving running code

A hot reload never frees or rewrites code that may still run: running and sleeping frames keep the
bytecode they started with, and removed procs and variables stay allocated for those frames and for
old call sites (see
[retained procs and variables](../reload/0012-the-running-world-keeps-its-definitions-and-vars.md)).
Before writing to the running world, preparation allocates what it needs and runs its checks,
planning new type trees and proc name maps ahead of time for parent changes, and re-checking
requests dmasm should never make (an unsupported built-in or a mob-only built-in on a non-mob type)
so that a disagreement between the two sides refuses the reload instead of writing to the wrong
table. The world runs its old code until the last preparation step succeeds.

## Unsettled types from a failed reload

New types are the exception to staged preparation: because code and variables need a type to exist
before they can refer to it, `add_types` adds new types to the running world first. If preparation
fails afterward, those types remain allocated and unused, and the error reports how many were left.

Each type added by a failed reload stays recorded with its parent in `UNSETTLED_TYPES` until a
reload that adds it succeeds. It starts as a copy of its parent, sharing the parent's variable
tables, declared variables, and init proc while receiving its own built-in values. A later reload
that adds a variable to the parent therefore reaches the unsettled type too, whereas a changed
default or init proc reaches only the parent.

When a later reload adds an unsettled type again:

- **Same parent:** `add_type_again` always resets the type to what adding it fresh would produce
  (re-inheriting all built-ins, sharing the parent's current variable tables, declared variables,
  and init proc, writing the new built-ins, and dropping its cached appearance). Resetting
  unconditionally rather than comparing against the previous state also covers changes a comparison
  would miss, such as a parent whose transform changed when the parent itself was reparented or an
  earlier reset that failed partway, at the cost of a few leaked references to old tables and a
  dropped cached appearance per retry. Reset types count as changed appearances so the warning that
  verb and built-in changes reach only new instances is given, and instances created before the
  retry keep their existing values.
- **Different parent:** The reload is refused before anything is written. Reparenting works from a
  request that a change set produces only for types present in both source snapshots, and a new type
  is not in the old snapshot.

## Partial failures during apply

A failed preparation leaves only unused allocations: any new types added first, and entries already
appended if `append` fails partway or the resource step after it fails (including new globals in
`global.vars` only in the latter case, because `append` adds them last). The error lists the
appended entries left behind.

Once preparation succeeds, `apply` keeps no undo log: a failed step is recorded in the result, the
remaining steps still run, and the reload is reported as applied. What can still fail during `apply`
is allocations in BYOND's tables, which fail only when memory runs out (checking them beforehand
would require preallocating every write). If copying a proc's code for its new local variable names
fails, the new code is still installed and new calls show the old names. A runtime error from an
initializer that `apply` runs is reported as a warning rather than a failure, because it is the
world's own DM code going wrong rather than the reload.

## Applies to

- `debug_server/src/hot_reload.rs`: `prepare`, `add_types`, `add_type_again`, `append`, `apply`,
  `UNSETTLED_TYPES`, `mob_writes_fit`
- `debug_server/src/server/reload.rs`: `prepare_hot_reload`
- `debug_server/src/reload_reparent.rs`: `prepare`, `inherit_all_builtins`
- `debug_server/src/reload_inherit.rs`: `prepare`
