# Choosing variable IDs for new locals and parameters

A proc's locals and parameters tables list variable name IDs. BYOND initializes each local from the
global slot of its variable ID, so a local whose ID has a non-`null` global value would start with
that value. For a parameter, BYOND uses the name ID only to match named arguments.

For each local, `locals_table` picks a variable ID of that name whose global slot is `null`. If no
ID with that name has a `null` slot, it takes the first variable ID of any name with a `null` slot,
failing the reload if there is none, so every local starts as `null`. A changed proc whose number of
locals stays the same keeps its table and relies on per-address name storage (see
[frame ordering and local variable names in call stacks](../auxtools/0013-reading-call-stacks-frame-order-and-local-names.md)).

A new parameter can take any variable ID with that name. If no variable has that name, the reload
adds a new variable name with a `null` value.

Because BYOND does not create empty misc entries well (see
[empty misc tables and locals-table references](0033-empty-misc-tables-and-table-references.md)), an
empty list reuses an existing empty table rather than creating one:

- A new proc entry with no locals or no parameters shares an empty table found on another proc.
  DreamMaker's procs share a single empty table the same way.
- A changed proc that loses all of its locals also shares an empty table found on another proc, and
  if no proc has one, the reload fails and asks for a rebuild.
- The evaluation and spawn stubs return to the empty table they were built with.

## Applies to

- `debug_server/src/hot_reload.rs`: `locals_table`, `empty_table`, `prepared_code`,
  `AddedVars::param_name`
- `debug_server/src/server/eval.rs`: `call_with_locals`
- `debug_server/src/server/spawn.rs`: `set_stub_locals`
