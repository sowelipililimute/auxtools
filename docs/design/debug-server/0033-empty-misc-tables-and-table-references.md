# Empty misc tables and locals-table references

Variable tables, declared-variable tables, proc lists, locals tables, and built-in value lists are
BYOND misc entries (see
[BYOND misc entry layout and interning](../auxtools/0012-byond-misc-entry-layout-and-how-auxtools-interns-one.md)
for their layout and reference count). BYOND does not create empty misc entries well. In a built
world, an empty variable table or declared-variables table is stored as `NONE`, and a type with no
procs has no list entry.

Reloads follow the same convention: an empty variable table, declared-variables table, or built-in
value list is stored as `NONE`, and a removal that empties a type's proc list stores `NONE`.

A locals table created by a reload (`LocalsTable::Made`) holds its own reference, which passes to
the proc receiving it. A table shared with another proc (`LocalsTable::Shared`) carries none, so the
reload takes one for the new owner. When a reload adds a proc entry, it takes a reference to the
shared empty table for each locals or parameters word that names it. Because a table the reload
creates is never empty, an empty table on a new entry is always the shared one.

## Applies to

- `debug_server/src/hot_reload.rs`: `TypeVars::intern`, `LocalsTable`, `apply_code`, the proc list
  update in `apply`, `reference_empty_tables`, `append_entries`, and `misc_references`
- `debug_server/src/reload_inherit.rs`: `set_listed`
