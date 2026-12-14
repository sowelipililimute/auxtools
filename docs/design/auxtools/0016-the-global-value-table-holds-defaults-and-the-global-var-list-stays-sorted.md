# Global variable defaults and the sorted global variable list

BYOND's global value table is indexed by variable ID and holds global variables, static variables,
and variable defaults, so writing a slot also changes the default that other code starts from. In
particular, a new local variable starts from the slot for its variable ID (see
[choosing variable IDs for new locals and parameters](../debug-server/0032-choosing-var-ids-for-new-locals-and-parameters.md)).

BYOND's global variable list is a misc entry of `(variable ID, flags)` pairs that `global.vars`
searches with binary search, sorted by the string ID of each variable's name rather than the name's
text. Adding a pair out of order causes `global.vars` to miss variables.

The list holds every global, type static and const, and proc static and const under its plain name,
each flagged `STATIC` (and `CONST` for a const). Nothing in the list distinguishes a global from a
static of the same name, so `global.vars[name]` reads whichever matching entry the binary search
reaches. DreamMaker's variable numbering does not separate them either. The built-in `vars` is not
in the list.

## Applies to

- `auxtools/src/runtime_tables.rs`: `global_values`, `global_vars`, `set_global_value`,
  `set_global_words`, `global_value`, `add_global_vars`, `global_var_ids`, `add_variable`
