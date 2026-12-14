# Resolving type ancestry through parent links

A type's path does not determine its ancestors (`/obj` inherits from `/atom/movable`, and
`parent_type` can change ancestry), so hot reload follows parent links, never path prefixes.

Built-in types cannot change parents at run time, though source code can declare a parent for one
(`/client` can declare `/datum`). A parent change is refused when:

- the type is a built-in type
- its instances would become a different built-in type (such as a subtype of `/obj` under `/mob`)
- the new parent is a subtype of the type
- the new parent is the root
- the new parent is neither in the running world nor among the plan's new types

## Applies to

- `dmasm/reload/src/reload.rs`: `declared_elsewhere`
- `dmasm/reload/src/reload_reparent.rs`: `builtin_base`, `reparent`
