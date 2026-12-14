# Chain lookup of variables and procs

In a chain such as `a.b.c`, `a:b()`, or `x::name`, DreamMaker resolves each step from the preceding
value's type, falling back to an untyped search across the type tree in several positions. dmasm
must find the same target because the variable decides whether a read is a static global, a const,
or a plain field (see
[reading static and const variables from global slots](0004-statics-and-consts-are-read-from-global-slots.md)),
and the proc decides the call's name and return type.

## Typing and lookup rules

- After an index, DreamMaker ignores the list's declared element type, so a field of a list element
  is looked up untyped. Subsequent `.` steps keep that untyped fallback (`After::Loose`) whenever a
  field along the chain is untyped, until a call with a declared return type resets it.
- After a call to a proc defined in code, only `.` uses the proc's declared `as /type` return type.
  With no declared return type, `.` falls back to the untyped search and subsequent `.` steps stay
  `After::Loose`. `:` after a call is always untyped.
- Computed non-variable receivers other than list literals and built-in proc calls (such as
  `(a || b)`, `new /datum/w()`, `"abc"`, or `(.)`) also start as `After::Loose`.
- A built-in proc's result is untyped and is treated as a plain value rather than a call result.
  `.name` after a built-in proc therefore finds no declaration (a plain field), unlike `.name`
  after a user proc with no declared return type.
- `x:name` resolves to `x`'s own or inherited variable if its type has one, or else the last
  declaration among its subtypes. When `x` has no type or is a `/list`, it resolves to the last
  declaration among all types. When a typed `x` has no declaration under its type, DreamMaker does
  not fall back to all types (see the deliberate limit in [Type order](#type-order), issue #360).
- `x:name()` searches procs the same way (every type when untyped or `/list`) and never finds a
  global proc.
- `x::name` names a variable of `x`'s declared type, or what an untyped `x:name` finds when `x` has
  no type.
- `global.name` and `global:name` resolve only to variables declared at the root, either a global
  declared in code or a built-in global such as `vars`. DreamMaker rejects type or proc `static`
  and `var/global` variables, along with object variables such as `type`, as undefined variables.
- At the head of a `::` type path, `.` searches upward: `/datum/config.settings` resolves to
  `/datum/config/settings`, then `/datum/settings`, then `/settings`.

## Type order

"Last" means last in DreamMaker's type order, which follows inheritance (`parent_type`) with each
type before its subtypes. "Its subtypes" in the `x:name` rule likewise means subtypes by
inheritance.

The order builds on two helpers:

- **Creation order:** First the types `stddef.dm` defines, in its order (`STDDEF_TYPES`, with
  `/mutable_appearance` added after `/regex` before BYOND build 515.1643). Next, types in the order
  a definition in code first names each (`Type::first_named`, where a definition names every type
  along its path and mentions in code name none). Last, engine types that no definition names, in
  BYOND's own order (`ENGINE_TYPES`). Membership in `stddef.dm` is decided by path, never by where
  the parser records the declaration, so a code block naming `/regex` does not make it a code type.
- **Path-tree preorder:** Each type followed by its path children, with siblings in creation order.

Types without a parent (`/datum`, `/client`, `/list`, and `/world`) come in creation order. Each
type's subtypes follow it in three groups:

1. Its path children, in creation order.
2. Types placed under it by `parent_type` in code, engine types BYOND places under a parent other
   than their path (`/atom` and `/image` under `/datum`, `/area` and `/turf` under `/atom`, `/obj`
   and `/mob` under `/atom/movable`, and from 515.1643 `/mutable_appearance` under `/image`), and
   before 515.1643 `/mutable_appearance` (which `stddef.dm` places under `/image`), all in reverse
   path-tree preorder.
3. Under `/datum` only, root types that do not set `parent_type`, in reverse path-tree preorder.

Because groups 2 and 3 reverse path-tree preorder, the first-defined of two root types is found,
`/obj` and `/mob` resolve to whichever code names first, `stddef.dm` types and their subtypes come
after code's, and `/image` comes before `/atom` when code names neither.

DreamMaker ignores engine built-in declarations of a name whenever code or `stddef.dm` declares it
among the types a lookup searches, falling back to engine built-ins only when none exists. The
parser declares the target build's built-ins for `stddef.dm` types directly, so dmasm treats them as
`stddef.dm` declarations except on `/dm_filter`, where `STDDEF_FILTER_VARS` excludes the built-in
`type` variable. The order depends on the target BYOND build because `/mutable_appearance` moves
from `stddef.dm` to an engine type in 515.1643 (`VisitingOrder::for_build`, with
`visits_mutable_appearance_at_root` marking the threshold). See
[BYOND build predicates in `target.rs`](0010-build-predicates-in-target.md) for its per-build
built-in members and hidden inherited built-ins.

Deliberate limit: when no type under a typed value's type declares the name, DreamMaker reads a
built-in variable of that name as a plain field (`x:CGI` with `var/atom/x`) or refuses the name as
undefined when no built-in declares it. dmasm falls back to the untyped lookup over all types. When
that finds an ordinary variable, dmasm reads it as a plain field by name, which is the same code.
When it finds a `static` or `const` (which dmasm would read from a global slot), dmasm refuses the
access as unsupported (`falls_back_to_another_types_global`, see
[refusing cursed DM code as unsupported](0037-cursed-code-is-unsupported.md)).

DreamMaker honors `parent_type` set in code on `/atom`, `/mob`, `/obj`, `/turf`, `/area`, and
`/image` (and `/mutable_appearance` where it is an engine type), while the parser and
`ENGINE_PARENTS` give those types fixed parents. dmasm refuses to compile any proc of a world that
sets `parent_type` on one of them (`VisitingOrder` records it), because every lookup would use a
type tree DreamMaker does not build. `parent_type` on other types, such as `/client`, is followed as
before.

Hot reload recompiles `x:name` and `x:name()` readers whenever the type order changes which
declaration a name resolves to (`lookups_changed`), including when a type is re-parented.

`VisitingOrder` is computed once per object tree and passed alongside the tree. It is never cached
by the tree's address, because a new tree allocated at a reused address would inherit an older
tree's order. Name lookup also uses no thread-local storage, because debugger expressions are
compiled on BYOND's main thread, where thread-local access is avoided.

## Applies to

- `dmasm/compiler/src/compiler/procs.rs`: `After`, `field_var`, `call_result`, `start_type`,
  `colon_var`, `colon_proc_type`, `callee_type`, `scope_var`, `last_declaring`, `scope_head_type`,
  `VisitingOrder`, `VisitingOrder::for_build`, `BuiltinKinds`, `Created`, `creation`, `child_place`,
  `lookup_parent`, `resolve_proc_path`, `type_proc_path`, `ENGINE_TYPES`, `STDDEF_TYPES`, `STDDEF_FILTER_VARS`, `is_root_global`,
  `falls_back_to_another_types_global`, `sets_parent_type`
- `dmasm/compiler/src/compiler/follow.rs`: the `Field` arm of the chain
- `dmasm/compiler/src/target.rs`: `visits_mutable_appearance_at_root`
- `dmasm/reload/src/reload.rs`: `Snapshot::from_tree`, `lookups_changed`
