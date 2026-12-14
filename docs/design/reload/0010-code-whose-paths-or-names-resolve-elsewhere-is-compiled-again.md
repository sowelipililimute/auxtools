# Recompiling code when proc paths or bare names retarget

Compiled code stores proc IDs rather than paths. Unchanged code is therefore compiled again when a
proc path in it resolves to a different definition after a hot reload, or when a bare name switches
between a member variable or proc added or removed by the reload and a global (inside a type's code,
a bare name binds to a member while one exists and to the global otherwise).

The reload's path resolution must match DreamMaker's, or reloaded code would call a different
definition than a fresh build. See
[proc path resolution](../debug-server/0040-resolving-proc-paths-as-dreammaker-does.md) (paths with
and without `/proc/`) and
[proc names and references](../compiler/0027-proc-names-references-and-definition-order.md)
(`type::name()`, `.proc/name`). For `type::name()`, when the nearest defining type is the root, the
call resolves to the global proc's declaration.

The source scan that locates affected code is deliberately approximate: a false positive costs only
an extra compile, because the new code is compared against the old (`same_code`) and unchanged
results are dropped. The scan keeps each local variable in scope from its declaration to the end of
its block, as in DreamMaker, while treating the local's own initializer and a loop's list expression
as outside its scope so names there still count as possible member or global uses.

## Applies to

- `dmasm/reload/src/reload_retargeted.rs`: `Retargeted`, `resolve`, `last_definition`, `type_call`,
  `declared_from`, `proc_might_name`, `same_code`, `local_reads`, `walk_scopes`
