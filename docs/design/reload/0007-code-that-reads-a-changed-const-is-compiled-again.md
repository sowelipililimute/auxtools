# Recompiling code affected by changed `const` values

DreamMaker folds a `const` into compiled code everywhere except where it is read on its own (a
standalone read position), where it reads the `const`'s variable directly. `read_alone` records
DreamMaker's standalone positions, keyed by expression address, and must match DreamMaker exactly: a
missing position folds a `const` that DreamMaker reads from its variable, and an extra one does the
reverse. For example, arguments of a call to a proc defined in code (including `..()` and `.()`) are
read alone, whereas arguments of a built-in proc are folded.

Following DreamMaker's folding rules, a chain of `.`, `:`, or `::` ending in a `const` is folded
from the declared types along the chain. A proc is compiled again when:

- A `const` folded into it changes value, or a variable in such a chain is retyped so the folded
  value changes.
- A chain now resolves to another type's `static` or `const`, because existing bytecode still reads
  the variable of the declaration it was compiled against. `chain_rebinds` detects this by comparing
  each chain's targets in the old and new snapshot through `chain_targets_in_proc`.
- A local `const` in the proc takes a new value, even when its code is unchanged. BYOND keeps a
  proc's local `const` in its own variable, which standalone reads access and the world updates when
  the proc is reloaded. That value can change through a changed `const` or default, a variable it
  reads taking another declared type, or an `x:name` lookup finding another declaration.
  `StaticVar::constant` tells the world to set the variable to the new value.

For hot reload, only a `const` declared in code and `parent_type` count as type-tree constants
(`is_tree_constant`). `parent_type` is fixed by the type tree and handled by the reparenting path.
Other built-in `const` variables that a type definition can set are not type-tree constants: changes
to `/world` variables such as `view` are deferred as changed world settings until a rebuild, and
changes to other built-in variables such as `/client`'s `bound_x` update the type's
[built-in variable defaults](0014-built-in-var-defaults-and-removed-built-in-overrides.md) instead.

## Applies to

- `dmasm/reload/src/reload.rs`: `read_alone`, `folds_changed`, `chain_rebinds`,
  `local_const_users`, `StaticVar::constant`, `is_tree_constant`
- `dmasm/reload/src/reload_reparent.rs`: `inherited_changes`
- `dmasm/compiler/src/compiler.rs`: `chain_targets_in_proc`
