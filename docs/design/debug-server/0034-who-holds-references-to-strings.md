# String reference ownership in world tables

BYOND counts string references, so if a count reaches zero while something still holds the ID, that
ID can later name another string. The debugger tracks every string it installs in world tables and
releases a reference only when replacing its own string.

## World tables

BYOND's references differ by structure. Strings from the `.dmb` hold no reference the debugger may
release. Adding a proc entry takes a reference to its path and each setting string, but none to its
basename, and replacing one of those strings later releases BYOND's reference. An existing
variable's entry holds a reference to its name, the world's table of variable names holds one to
each built-in variable's name, and bytecode holds no counted reference.

Installed strings are tracked in `PROC_STRINGS`, `TYPE_STRINGS`, `TABLE_STRINGS`, and
`LISTED_STRINGS`, all cleared at world end. For a new proc, the debugger records the path and
setting strings it created as held and leaks its own reference to the basename. A variable table
naming an existing or built-in variable takes no reference for the name, and strings from the `.dmb`
are never released.

## Strings interned during assembly

Each assembly collects one reference per distinct interned string (`CodeStrings`) and passes
ownership to whatever holds the bytecode:

- **Failed assemblies** release their references at once.
- **Hot reloads** keep their strings for the world when `append` succeeds or fails after adding
  procs, and release them if it fails after adding only variables. Replaced reload code stays in
  memory and can still run on sleeping frames, so reload strings stay held until the world ends.
- **Evaluations** hold their strings in each cache entry until the cache empties. A run releases its
  strings only when no new stub frame is asleep (see
  [what an evaluation caches and returns](0012-what-an-evaluation-caches-and-returns.md)), the code
  has no `spawn`, and the call returned its list or ended with a runtime error. A `spawn` keeps them
  because the spawned block runs later from the same bytecode. Otherwise they are kept for the
  world. A run cut off by the world ending forgets its strings instead of releasing them. Internal
  evaluations follow these same rules.
- **Spawned evaluations** hold their strings from queueing until `spawn_done` applies the same rule.
- **Installed stub code** holds one extra reference per string while installed, because the debugger
  still reads stub bytecode after a run is released (disassembly, function breakpoints on a stub,
  and line breakpoint indexing, which reads every proc's file operand). Previous code's references
  are released when new code is installed and forgotten at world end.

`KEPT_FOR_WORLD` holds at most one reference per string and is forgotten, not released, at world
end. A variable name lookup during assembly creates the name string only for the lookup and releases
it at once: a name found in the world's table of variable names is already held by that table and
bytecode refers to it by table index, so assembly needs no reference.

## Applies to

- `debug_server/src/hot_reload.rs`: `PROC_STRINGS`, `hold_setting`, `TYPE_STRINGS`,
  `TABLE_STRINGS`, `hold_table_strings`, `LISTED_STRINGS`, `hold_listed`, `inherit_listed`,
  `append_entries`, `append`, `assemble_with`
- `debug_server/src/reload_inherit.rs`: `copy_table_entry`
- `debug_server/src/assemble_env.rs`: `CodeStrings`, `KEPT_FOR_WORLD`, `HELD_BY_INSTALLED`,
  `Assembled::install`, `assemble`, `variable_name_index`, `get_string_index`,
  `get_variable_name_index`
- `debug_server/src/server/eval.rs`: `Evaluation::run_stub`, `eval_code`
- `debug_server/src/server/spawn.rs`: `Spawn`, `Spawns::running`, `next_spawn`, `spawn_done`
