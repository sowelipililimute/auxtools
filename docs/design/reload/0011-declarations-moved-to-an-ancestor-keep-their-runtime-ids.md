# Preserving runtime IDs when declarations move to an ancestor

Existing instances and compiled code already use a subtype's variable IDs, values, and proc IDs.
When an edit moves a declaration from a subtype up to an ancestor, existing subtypes keep those
runtime IDs and values, the rest of the type tree receives the ancestor's declaration, and the
subtype's proc becomes an override.

- `NewVar::moved_from` lists the subtypes whose declaration moved up. Those subtypes and their
  descendants keep their runtime declaration, while any other redeclaration of the name is a
  duplicate.
- Moving a variable to an ancestor that declares it `static` or `const` is refused
  (`MovedVarConflicts`), because the ancestor's global slot would conflict with the subtype's.
- `__PROC__` gives an override's path without `/proc` (see
  [proc statics and `__PROC__` path](../compiler/0005-proc-statics-and-proc-path.md)). When a proc's
  declaration moves up, the definition left on the subtype becomes an override and its `__PROC__`
  text changes, so it is compiled again when its compiled code differs, even though its source did
  not change.

## Applies to

- `dmasm/reload/src/reload_moved.rs`: `var_moved_up`, `var_moved`, `moved_from`, `proc_moved_up`,
  `moved_users`
- `dmasm/reload/src/reload.rs`: `NewVar::moved_from`
