# Unlinking and reinserting changed appearances

BYOND stores appearances in a red-black tree ordered by its appearance comparator and threaded with
links to the next smaller and next larger node. Changing an appearance's icon or mouse pointer
changes its tree order, and BYOND's insert always allocates a new slot instead of moving an existing
entry, so `repoint` unlinks changed nodes with BYOND's own functions and reinserts them using
BYOND's comparator and node layout so BYOND can keep searching and rebalancing the tree.

## Finding unlink, rebalance, and layout offsets

Both unlink and rebalance take `(tree, node)` and return a node, using `cdecl` on Linux and
`thiscall` on Windows.

- **Windows:** `appearance_tree_unlink` and `appearance_tree_rebalance` match each function's own
  code directly with no call hops.
- **Linux rebalance:** `appearance_tree_rebalance` anchors on its appearance-sized sentinel
  allocation branch (`0xE8` before `516.1648`, `0xEC` from `516.1648`) and verifies both directions
  of the control-flow edge, that the allocation branch jumps back immediately after the prologue's
  `je` and that the prologue's `je` targets the allocation block.
- **Linux unlink:** GCC keeps 21 identical copies of the tree-unlink template instantiation in
  `libbyond.so`, so signature matching alone is ambiguous. The resolver matches all candidates by
  unlink's own entry and tree-check bytes, resolves `appearance_tree_rebalance` independently, finds
  the release path that calls that rebalance after testing the returned node's 16-bit color, checks
  that the release color displacement matches rebalance's color offset, and accepts only the unique
  unlink candidate called immediately before that color test.
- **Manager global:** `appearance_manager` anchors directly on the ID-table lookup accessor
  (`GetAppearanceById`) with no call hops, rather than hopping out of `appearance_send`.
- **Layout offsets:** Every node link (`left`, `right`, `parent`, `larger`, `smaller`), node
  metadata (`id`, `color`), manager field (`tree`, `table`, `capacity`), and payload field (`icon`,
  `overlays`, `underlays`, and all three 8-byte mouse pointers) is read from BYOND's machine code
  into `AppearanceLayout`, while `refcount` and the three extra appearance-ID slots following the
  mouse pointers live in `HolderLayout`, all resolved through `RegMemDisp` or verified retain-call
  recipes. `smaller` and `larger` come from the threaded-list tail targeted by unlink's first `je`.
  On Linux, comparator and pointer recipes read through `EBX` rather than `ESI`, and
  `APPEARANCE_INSTALL_TABLE` and early `appearance_node_refcount` anchor after the alignment gap,
  because GCC emits `lea esi, [esi+0x0]` as a multi-byte NOP that `RegMemDisp` on `ESI` would count
  as displacement `0`.
- **Ownership, setters, and refcount wrappers:** On Linux `515.1644+`, separate-code linking places
  `appearance_set`'s `.rodata` switch table outside the executable segment, so holder cases are
  matched by identity against `inc_ref_count`'s tag checks inside `.text` rather than reading the
  jump table. Linux wrapper and thunk resolvers step on instruction boundaries rather than scanning
  raw bytes for `0xE8`/`0xE9`, because ASLR-relocated immediates can contain those bytes. For the
  same reason, `turf_pinned_check` in `resolve_turf_record_offsets` requires the platform's
  following conditional branch (`75` on Linux before `515.1644`, `74` on Linux `515.1644+`, and
  `0F 85` on Windows) and keeps scanning on mismatch so the observed relocated call displacement
  sequence does not trigger a false match. `appearance_set` takes `(tag, id, appearance)` via
  `regparm(3)` (`eax`, `edx`, `ecx`) on Linux and `cdecl` on Windows. `appearance_retain`,
  `appearance_release`, `appearance_misc_release`, and `appearance_turf_gc` take one stack argument
  on both platforms.

## Invariants and limits

- **Fail-closed validation with optional dedup fallback.** Core resource-reload validation
  (`AppearanceLayout`, tree/bounds/send functions, and manager/connection globals) and dedup
  validation (`HolderLayout`, retain/release/setter/GC functions, and holder/type-cache globals)
  split so `check_module` enforces both on every supported build while runtime `find` keeps core
  resource reload working (warning on duplicates) if dedup-only recipes fail on a future build.
  This replaces a `NEWEST_CHECKED` cap: newer builds work when validation passes and fail closed if
  BYOND moves a field or section. `Appearances::new` rejects a null manager and rejects a null ID
  table whenever capacity is non-zero or the tree root is non-null, while allowing a null table for
  an empty tree with zero capacity.
- **Blank `0xFFFF` node.** Once there are more than 65,535 appearances, BYOND puts one blank node
  with ID `0xFFFF` (`UNUSED_ID`) into the tree with no ID-table entry. Code walking the tree must
  expect it and never look it up by ID or select it as a merge source or survivor, and the tree
  check accepts exactly one such node while rejecting any other node whose ID does not lead back to
  it. All inner child and parent walks in `Appearances::check` are bounded by `MAX_TREE_DEPTH` so a
  corrupted cycle fails instead of looping, and the final node's `larger` thread must be null.
- **Unlink, rebalance, and reinsertion.** After unlinking, the returned node goes to rebalance only
  when it is not red. Equal nodes always go left on reinsertion, so equal appearances form a
  contiguous run in the threaded list. All changed nodes are reinserted into a valid tree before
  calling any BYOND routine capable of releasing an appearance.
- **Fail-closed duplicate merging.** A duplicate is merged only when its live strong refcount
  matches movable accounted owners exactly (direct holders, type caches, and parent overlay/underlay
  or extra appearance slots) and checked `u32` refcount headroom covers every pin, transferred
  reference, shared parent/turf misc retain, and temporary child retain. Deliberate limits left in
  place with a warning: unaccounted references (`0x3A` DM appearance values, connected client
  caches), step-offset appearances, pinned turf records, turf overlay lists referencing the
  duplicate, self-references, exhausted refcount headroom, and unavailable misc interning or dedup
  tables.
- **Reference balance, GC, and parent rebuild invariants.** Per-type cache slots retain their
  appearance when populated; `forget_type_appearance` always clears the slot to `NONE` first and
  releases the evicted ID when `release_fn` is available, so ordinary code hot reload never breaks
  if appearance recipes fail. During merging, the survivor stays pinned across the entire
  equivalence class so `appearance_turf_gc(1)` (with its timestamp guard zeroed) cannot free it
  before later duplicates redirect live owners to it. Obj/mob secondary slots are lazy
  `GetAtomAppearance` caches cleared to `0xFFFF` for BYOND to recompute on read. Interned misc
  entries are shared by value and must never be mutated in place, so parent replacements are
  interned and retained before unlinking (rolling back on error), already-rebuilt parents stay
  queued on partial failure, duplicates are freed only through BYOND's reference-counted release
  (never raw tree-release), and released IDs are excluded from resends.
- **Bounds recomputation.** `repoint` records which appearances show each changing one before
  unlinking or writing anything, recomputes bounds in topological order (users after the overlays
  and underlays they show), and recomputes bounds again for surviving touched nodes whenever parent
  rebuilds occurred. When a cycle in overlays and underlays means that order cannot be completed,
  the appearances left over follow in discovery order and an appearance's bounds can be computed
  before an overlay's it shows.
- **Failure boundary.** Before anything changes, `repoint` returns `Err` with nothing touched
  (unsupported build, failed core recipe or layout validation, uninitialized manager or table, or
  failed pre-change tree check). Once unlinking begins, it never returns `Err`: unmerged duplicates
  and a failed post-change check become warnings, the latter telling the user to restart the world
  because the change cannot be undone.

## Applies to

- `auxtools/src/appearance_tables.rs`: `AppearanceLayout`, `HolderLayout`,
  `resolve_and_validate_core`, `resolve_and_validate_dedup`, `validate_core_symbols`,
  `validate_dedup_symbols`, `check_module`, `find`, `release_fn`, `Appearances::new`,
  `Appearances::insert`, `Appearances::check`, `Appearances::census`, `Appearances::equal_class`,
  `Appearances::merge_duplicate`, `Appearances::rebuild_parent`, `shown_in`, `bounds_order`,
  `repoint`
- `auxtools/src/raw_types/misc.rs`: `add_ref`, `refcount`
- `auxtools/src/runtime_tables.rs`: `forget_type_appearance`, `intern_misc`,
  `intern_misc_unretained`, `misc_intern_available`
- `debug_server/src/hot_reload.rs`: `apply` (propagates `forget_type_appearance` failures)
- `auxtools/src/registry.rs`: `resolve_with_trace`, `resolve_traced`,
  `resolve_appearance_unlink_tail`, `resolve_appearance_set_member`, `resolve_turf_record_offsets`,
  `turf_pinned_check`
- `auxtools/src/registry/linux.rs`: `resolve_custom`, `appearance_manager`,
  `appearance_tree_unlink`, `appearance_tree_rebalance`, `appearance_retain`, `appearance_release`,
  `appearance_set`, `appearance_turf_gc`, `appearance_misc_release`, and appearance layout and
  holder recipes
- `auxtools/src/registry/windows.rs`: `resolve_custom`, `appearance_manager`,
  `appearance_tree_unlink`, `appearance_tree_rebalance`, `appearance_retain`, `appearance_release`,
  `appearance_set`, `appearance_turf_gc`, `appearance_misc_release`, and appearance layout and
  holder recipes
- `auxtools/examples/check_recipes.rs`: appearance layout validation
- `debug_server/src/resource_reload.rs`: `apply` (passes warnings on)
