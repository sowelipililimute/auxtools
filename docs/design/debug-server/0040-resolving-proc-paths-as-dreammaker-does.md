# Resolving proc paths as DreamMaker does

Reloaded code names procs by path and resolves them using DreamMaker's rules, which depend on
whether `/proc/` or `/verb/` appears in the path. BYOND keeps an ordered list of overrides per proc
path, where an override written before the declaration can come first (see
[proc names, references, and definition order](../compiler/0027-proc-names-references-and-definition-order.md)),
and the first-entry and first-override rules below depend on that order.

- A path with `/proc/` or `/verb/` names the declaration: the entry whose own path contains
  `/proc/` or `/verb/`, or else the first entry (`declaration`).
- A path without `/proc/` or `/verb/` names the first override whose own path is exactly that path
  (`first_override`). DreamMaker refuses the path when the declaration is the only definition.
- Because `text2path()` does not resolve a proc path without `/proc/` or `/verb/`, a failed type
  lookup in `type_of` falls back to `first_override` and builds a proc reference value from its ID.
- When a new declaration is added that existing declarations now reach with `..()`, those
  declarations become overrides and their paths lose `/proc/`. A reload updates those paths the same
  way, and only a new declaration triggers it, never a new override.

## Applies to

- `debug_server/src/assemble_env.rs`: `declaration`, `declares`, `entry_path`, `first_override`,
  `get_proc_index`, `get_type`, `type_of`
- `debug_server/src/hot_reload.rs`: the relinking step of the new-proc code
