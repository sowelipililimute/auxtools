# How dmasm orders global and static initializers

[The global init proc](0004-a-reboot-after-a-reload-runs-dmasms-global-init-proc.md) must run
initializers so that whatever an initializer reads is ready first. Because BYOND's ordering is
complicated, dmasm computes its own order from source declarations rather than porting BYOND's
algorithm or reading the build's order. The aim is an order that matches on checked codebases rather
than an exact copy, so it may differ from a real build in cases not yet checked.

Declarations in the block of one `var` line form a DreamMaker path tree where entries starting with
the same path share a node (for example, `list/a`, `b`, and `list/c` under `var/global` are visited
as `a`, `c`, `b`), whereas declarations on separate `var` lines stay in source order. Root variables
declared with a leading `/` and a component after `var` in the same path entry (`/var/...` or inside
a `/var/<component>` block such as `/var/global`) come before all other declarations, in path-tree
order, while bare `/var` blocks stay in source order. Both come from `VarDeclaration::syntax` on
SpacemanDMM's parsed object tree. Files are ordered outermost first by the chain of `#include` lines
that first reaches them (each include resolves against the including file, then the `.dme`), with
unreached files last in first-read order, except that without a project directory or when
initializers are collected without proc statics every file stays in first-read order. Because
SpacemanDMM's parsed tree drops include order, dmasm rereads `#include` lines to recover it.

During the type-tree walk, an initializer runs in place when what it reads is ready and otherwise
waits. Afterward, waiting absolute root variables run first, then the built-in types DreamMaker
visits after user source (`LATE_TYPES`, `visited_late`), then passes over the rest. When a pass
makes no progress, one final pass runs, and if that also makes no progress, the remaining
initializers run in the order found, which settles any cycle.

Three BYOND build predicates apply only to this walk:

- From build 515.1643 (`visits_mutable_appearance_at_root`), `/mutable_appearance` is visited right
  after `/image`. Earlier builds visit it with the late built-in types (`visited_late`).
- From build 516.1648 (`defers_list_proc_initializers`), an initializer calling one of the list
  procs (`LIST_PROCS`) on a variable whose declared type is a list, or on a variable with no
  declared type, waits until the passes after the walk.
- From build 516.1685 (`runs_scoped_reads_last`), an initializer that has to wait and reads
  `/type::var`, where an ancestor of that type is never named in the source, waits for the final
  pass (`scoped_late`).

## Applies to

- `dmasm/reload/src/reload/global_init.rs`: `Walk`, `Walk::finish`, `Walk::block_prefixes`,
  `Walk::absolute_order`, `include_chains`, `LATE_TYPES`, `visited_late`, `LIST_PROCS`
- `dmasm/compiler/src/target.rs`: `visits_mutable_appearance_at_root`, `runs_scoped_reads_last`,
  `defers_list_proc_initializers`
