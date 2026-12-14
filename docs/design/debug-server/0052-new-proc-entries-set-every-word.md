# Building new proc entries explicitly

A hot reload adds four kinds of proc entries: new procs and verbs, `in` list procs, type init procs,
and prefab init procs. `NewEntry` sets all eleven words of every added entry from the reload's own
data instead of copying a template proc, so existing procs cannot leak their settings, locals,
parameters, or paths into new entries.

New entries match what DreamMaker writes in the proc table of a DreamMaker-built world under
DreamDaemon 516.1689:

- The flags word holds only the bits for the proc's `set` settings, defaulting to `0x4` (`waitfor`),
  with nothing above `0x3FF`.
- The settings word is `0xFF` for any proc without `set src` or `set invisibility`.
- Every proc with no locals and every proc with no parameters names the same shared empty misc table
  in that word (see [choosing variable IDs](0032-choosing-var-ids-for-new-locals-and-parameters.md)
  and [empty misc tables](0033-empty-misc-tables-and-table-references.md)).
- Type and prefab init procs have `NONE` for name, desc, category, basename, and next override.
- Each type's init proc is named after its own type, even when its current init proc is its parent's
  because it has no initializers of its own (a new subtype, or a built-in type gaining its first
  initializer by reload).

## Applies to

- `debug_server/src/hot_reload.rs`: `NewEntry`, `empty_table`, `prepare_init_proc`
