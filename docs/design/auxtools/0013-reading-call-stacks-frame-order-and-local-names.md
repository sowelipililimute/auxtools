# Frame ordering and local variable names in call stacks

BYOND stores a sleeping proc's stack frames in the reverse order of a running stack's frames, so
`CallStacks` reverses suspended stacks and both kinds list the innermost frame first.

Bytecode does not name its local variables or parameters (which is what allows procs with different
names to share bytecode), so auxtools keeps names per proc and code address in `LOCAL_NAMES` and
each frame shows the names for the address it runs. A reloaded proc, or a frame still running old
code, can need names the proc table no longer holds.

- `set_local_names` also snapshots the proc's current parameter names, so frames running that code
  keep them if a reload renames parameters.
- Before a proc takes over shared code (`own_code`), `keep_frame_names` saves the current names of
  other procs' frames running that code.
- Code that inspects frames must call `local_names_for` and `parameter_names_for` instead of reading
  the proc table.
- A reload can hand back bytecode that old frames already run, either because it only renames local
  variables or parameters (producing the same code) or because it restores code from before an
  earlier reload. Those frames must keep their names, so when the installed code's address already
  has different names, the reload puts the new names on a copy at a new address (`copy_code`).
- That copy needs one extra word in its code entry for the serial number (see
  [owning a proc's code entry](0011-auxtools-writes-a-procs-code-entry-only-when-the-proc-owns-it.md)),
  so a reload refuses the rename for code of 65,535 words or more, both when renaming local
  variables or parameters and when a reload only moves lines, with an error asking for a rebuild.

## Applies to

- `auxtools/src/debug.rs`: `CallStacks::from_context`, `LOCAL_NAMES`, `set_local_names`,
  `local_names_for`, `parameter_names_for`
- `auxtools/src/bytecode_manager.rs`: `keep_frame_names`, `give_own_entry`, `copy_code`, `new_entry`
- `debug_server/src/hot_reload.rs`: `names_need_copy`, `moved_names_need_copy`, names step of
  `apply_code`
