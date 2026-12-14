# Keying and invalidating the code index

The code index caches each proc's disassembled bytecode by proc ID, bytecode address, and length.
Because auxtools never rewrites bytecode in place for a reload, `Proc::set_bytecode` points the
proc at a separate allocation and keeps every allocation until the world ends so frames still
running replaced code keep running it. Different bytecode never shares an address with code that
is still allocated (so a reload misses the cache naturally), while giving a proc bytecode identical
to an earlier version returns that earlier allocation's address, which is safe for the cache
because the content there is the same.

- On reload, `proc_changed` drops the proc's entry and marks it changed for the per-file index
  (`by_file`), so file lists are reread even before the proc's next lookup.
- `running` reads replaced code at a frame's code pointer when it differs from the proc's current
  one. Old code differing from current code only in line numbers counts as current, so a frame
  running renumbered code reports the new line numbers and is not shown as old code.
- Old code is read in place with any breakpoints still installed, so bytecode containing breakpoint
  words is never cached.
- A new world in the same process assigns its procs the same IDs and can put bytecode at addresses
  earlier used by reloaded code, so `world_ended` and `world_loaded` clear the cache.
- BYOND counts a proc's words in 16 bits, so `Code::read` stops at the first instruction whose
  offset or index does not fit in a `u16` instead of wrapping.

## Applies to

- `debug_server/src/code_index.rs`: `of`, `running`, `proc_changed`, `by_file`, `world_ended`, `world_loaded`,
  `Code::read`
- `auxtools/src/bytecode_manager.rs`: `set_bytecode`
