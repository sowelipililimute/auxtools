# Changing a type's parent

A reload can change several parents at once, including moving a type into a subtree whose own parent
also changes. In a proc entry, `NONE` as the next override marks a declaration, or an override of a
built-in proc such as `New()` that has no code, and DreamMaker either refuses such a proc or links
it to the new parent's proc when a type changes parent.

Reparenting stages the new type tree and proc name maps before anything is written (see
[preparing reloads](0025-a-reload-never-frees-code-that-may-still-run.md) and
[type ancestry](../reload/0015-type-ancestry-comes-from-parent-links.md)). All new parents are
looked up by path before any change is staged, so every lookup sees the world as it was. Changes are
then staged from the outermost type inward, sorted by depth, so a nested change sees the ancestry
the outer change gives. For each of the type's own procs whose next override lies outside the type's
own chain, the next override becomes the first proc of that name in the new parent's lookup unless
that entry is marked as not linking. Otherwise it becomes `NONE`.

While reparenting is staged, every ancestry lookup during preparation (`type_and_ancestors`,
`TypeVars`, and the assembler's type lookups) goes through `parent_of`, which returns the staged
parent so preparation sees the new hierarchy before anything is written. Staged parents live in a
global (`STAGED_PARENTS`) rather than on the reload's state because the assembler and about a dozen
helpers read them through `parent_of`, and passing the map would change every signature on that
path. `StagedParents` ensures they never outlive one preparation, on any return path or panic.

## Applies to

- `debug_server/src/reload_reparent.rs`: `prepare`, `prepare_one`, `StagedParents`, `parent_of`
