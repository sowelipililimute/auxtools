# Finding the slots of statics and consts

BYOND stores globals, type statics and consts, and proc statics and consts in the same global value
table and [global variable list](../auxtools/0016-the-global-value-table-holds-defaults-and-the-global-var-list-stays-sorted.md)
under their plain names. DreamMaker allocates a slot in that list for every declared variable,
including unread statics and folded consts, in the order its initialization walk processes them
(moving deferred declarations to the end). All overrides of a proc share one static scope, and
nothing in the global variable list distinguishes a global from a proc static of the same name.

## Built ownership map

`PROC_STATICS` maps each proc static and const `(runtime ProcId, name, nth)` to its runtime
variable ID or an explicit unresolved entry, and keeps a reverse set (`owned_ids`) of all
proc-owned slots, including retired locals, disjoint from root globals and type-declared statics.

On initial load, rebuild, and reboot before replaying edits, the launcher sends `BuiltStatics`
alongside `SourceGlobals`. Once `PROC_STATICS` has been populated for a world (by `BuiltStatics` or
an applied reload), subsequent `BuiltStatics` messages from later clients attaching to that same
world are ignored so reloaded ownership is preserved until `forget_world` clears the map on
shutdown. The manifest lists every proc's declared static and const locals, its symbolic read
pairings, and for every name declared as a proc static or const, all built declarations in dmasm's
walk order with their literal values (when constant-foldable) and the normalized fingerprints and
operand reads of their computed initializers.

`debug_server` resolves `BuiltStatics` against the world's original proc bytecode, original global
init proc, type declared variables, live global values, and global variable list flags (`CONST`) in
four layers:

1. Type-declared statics and consts from each type's declared variables.
2. Proc bytecode read pairing against the proc's compiled reads or parsed line-range fallback.
3. Global init assignments matched by anchors, normalized instruction fingerprints (with debug
   instructions stripped and type paths normalized), and initializer order, also binding any proc
   static operands read inside a matched initializer.
4. Remaining table-only declarations matched against remaining non-init slots in walk order,
   partitioned by the `CONST` flag and checked for strict monotonicity with already-bound anchors,
   consistency with proven global reads, and exact matches against each candidate slot's live
   literal value (skipping mutable root globals only after `world/New`). Because
   [dmasm's initializer walk](../reload/0005-dmasm-orders-global-initializers-its-own-way.md) can
   differ from DreamMaker's order in rare edge cases, a live-literal mismatch leaves the affected
   entries unresolved rather than silently swapping sibling slots. Two table-only limits remain:
   equal-valued siblings cannot reveal an order swap, and a mutable proc static mutated before the
   first `BuiltStatics` manifest arrives can fail live-literal verification after startup because
   only mutable root globals receive the post-start exemption.

Incomplete or contradictory evidence leaves the affected entries unresolved rather than guessing or
binding to a same-named global. Unresolved `const` locals and unread literal-default statics are
marked replaceable, so a reload that starts reading them may safely allocate fresh storage
initialized to the literal value and promote the entry to resolved. Computed or previously read
unresolved statics are not replaceable and refuse any reload that requires them.

## Reloads and deferred initializers

Each reload sends every `locals::matched` pair in `LocalReads`, including unread statics and
consts. `prepare` resolves each proc's pre-reload runtime `ProcId` before override insertion or
removal, updates a staged copy of `PROC_STATICS` with kept, retired, and newly added proc statics,
and publishes it atomically in `apply` together with `SOURCE_GLOBALS`. Failed preparations leave
both maps unchanged, and retired or renamed slots stay in `owned_ids`.

A reload deferred until `world/New` because of resource files installs its global init proc early
with `early: true`, which leaves `SOURCE_GLOBALS` and `PROC_STATICS` untouched. `STAGED_DEFERRED`
accumulates staged ownership, pending slot allocations (both absent slots and replaceable
unresolved literal statics that `new_statics` will allocate), and override table changes across
every queued reload before `world/New`, so a second queued reload resolves its early initializer
operands against the first reload's renumbered locals and overrides. `world_data_loaded` clears
`STAGED_DEFERRED` before replaying the queued reloads against the live map.

## Globals, type statics, and evaluation

- A global's slot is the sole remaining slot of its name in the global variable list after
  excluding type statics and consts and `owned_ids` (falling back to `shadowing_procs` read pairing
  only before `BuiltStatics` arrives or when an entry of that name is unresolved). If several slots
  remain, a slot proven to be read as a global decides. Otherwise the lookup fails rather than
  guessing.
- Frame static lookup reads `PROC_STATICS` for the frame's runtime `ProcId`, returning unresolved
  or ambiguous errors when a declared static has no unique resolved slot.
- The debugger's globals scope lists each root global once, reading and writing the slot this
  lookup finds. Type statics and consts appear as `TYPE::name` under their topmost declaring type.
  Names outside `SOURCE_GLOBALS` and slots in `owned_ids` are omitted.
- `vars` resolves to the single slot named `vars` outside the global variable list that code reads
  as a global.
- A proc static in a global initializer uses the `StaticOwner { proc, new }` the compiler names for
  each initializer: an existing proc (`new: false`) resolves its slot in `PROC_STATICS` or
  `AddedVars::owned_statics`, while a newly added proc (`new: true`) resolves through
  `AddedVars::new_proc_ids` to the slot allocated for that new proc by the same reload.
- A type static or const resolves first to a static staged by this reload or to the only non-proc
  slot with that name, and next on its declaring type before any name-based lookup.

## Applies to

- `auxtools/src/runtime_tables.rs`: `global_vars`, `global_var_ids`
- `dmasm/reload/src/reload/global_init.rs`: `BuiltStatic`, `BuiltStaticKind`, `BuiltStaticValue`,
  `init_fingerprint`, `Snapshot::built_statics`
- `dmasm/reload/src/reload/locals.rs`: `Declared`
- `debug_server/src/reload_statics.rs`: `ProcStatics`, `SlotLookup`, `SlotState`, `RuntimeLiteral`,
  `StagedDeferred`, `unresolved_needs_refusal`, `resolve_world`, `resolve_manifest`,
  `extract_init_assigns`
- `debug_server/src/hot_reload.rs`: `PROC_STATICS`, `STAGED_DEFERRED`, `built_statics_given`,
  `stage_early_reload`, `commit_staged_deferred`, `deferred_reloads_starting`, `owned_slots`,
  `owned_slot`, `global_slots`, `new_statics`, `prepare_redeclared`, `WorldGlobals::global_slot`,
  `WorldGlobals::own_static`, `SOURCE_GLOBALS`, `source_globals_given`, `apply`, `listed_globals`,
  `listed_global_slot`, `type_static_owners`, `ReloadEnv::get_global_index`
- `debug_server/src/server/reload.rs`: `hot_reload`, `apply_hot_reload`, `world_data_loaded`
- `debug_server/src/server/values.rs`: `listed_globals`, `Server::globals_to_variables`,
  `Server::set_variable`
- `debug_server/src/server/render.rs`: the globals and built-ins case
- `auxtools-cli/src/reload.rs`: `built_statics`, `shadowing_procs`, `source_globals`,
  `without_existing_statics`
- `auxtools-cli/src/code.rs`: `Code::give_globals`, `Code::reload`, `Event::BuiltStatics`,
  `Event::SourceGlobals`
- `dmasm/reload/src/reload.rs`: `Snapshot::with_kept`
