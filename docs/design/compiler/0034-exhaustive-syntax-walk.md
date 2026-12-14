# Walking SpacemanDMM syntax trees exhaustively

`syntax.rs` names every variant and every field of SpacemanDMM's syntax tree with no wildcards.
When a parser update adds a node or field, the build fails there by design, and the fix is to
handle the new syntax rather than add a wildcard. A wildcard would silently skip new syntax in
every walker, including hot reload's reads and the compiler's name and static-read walks.

## Applies to

- `dmasm/compiler/src/syntax.rs`: `Node`, `walk_proc`, and the walk functions
