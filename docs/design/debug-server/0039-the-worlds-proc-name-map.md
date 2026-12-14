# The world's proc name map

Procs on `/world` are in no type's name map, and the world keeps its own. It lists later definitions
of a proc first, after any pinned procs, and the launcher's helper overrides are pinned (see
[the launcher's helper procs](0022-the-launchers-helper-procs.md)). BYOND builds the world's map
after global initialization and before `world/New`, overwriting any edits made earlier.

- Renaming a `/world` proc removes it from its old key and inserts it where the order holds: after
  the pinned procs and its own later definitions, and before the rest.
- A new `/world` proc that is not a verb is placed in the world's map by override number.
- Edits to the world's map wait until BYOND has built it. A reload applied earlier queues them and
  applies them at the first proc call after the map is built.

A type's proc name map is also left untouched in `set_named_procs` until BYOND has built it,
because an entry inserted earlier is duplicated when BYOND builds the map. That happens when the
launcher restores reloads early after a reboot and one adds an override (such as a new `New()`).

## Applies to

- `debug_server/src/hot_reload.rs`: `Rename`, `renamed`, `rename_world_proc`, `edit_world_names`,
  `make_waiting_world_edits`, `PINNED_WORLD_PROCS`, and the `/world` branch of the new-proc step
- `auxtools/src/runtime_tables.rs`: `set_named_procs`, `world_names_built`
