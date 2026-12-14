# Reserving new IDs before assembling reload bytecode

Code assembled during a hot reload refers to procs, variables, `in` lists, and prefabs by ID,
including additions from the same reload that do not exist in BYOND yet. Preparation therefore
reserves their IDs in the order BYOND will allocate them before assembling, counting new proc IDs up
from the current proc count.

`append` adds entries in that exact order: variables, procs, prefabs, `in` lists, type init procs,
and then new globals in `global.vars`. Any addition that fails or receives a different ID than
reserved stops the reload before any code is installed.

BYOND's `procdef_add` returns the ID of an existing proc whose entry matches the new one, which
happens for `in` list procs, prefab init procs, and type init procs. The reload accounts for this by
entry kind:

- **New procs:** Added through `append_proc` so they always get a fresh ID (see `add_proc` and
  `append_proc` in `auxtools/src/runtime_tables.rs`).
- **`in` lists:** Only the list index is checked, because a shared proc ID works as well.
- **Prefabs:** Only the instance ID is checked, not its init proc ID.
- **Type init procs:** The ID is not checked, because BYOND gives a type the same init proc as
  another type with identical init code and nothing else refers to an init proc by ID.

## Applies to

- `debug_server/src/hot_reload.rs`: ID reservation in `prepare`, `AddedVars`, `append`,
  `append_entries`
- `auxtools/src/runtime_tables.rs`: `add_proc`, `append_proc`
