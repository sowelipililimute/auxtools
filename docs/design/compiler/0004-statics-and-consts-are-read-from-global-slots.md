# Reading static and const variables from global slots

BYOND stores every static variable and every user-defined const variable (local consts included) in
a slot of `global_values`. Built-in consts of an object, such as `type`, differ per object and are
never globals or folded, while a number or text local const is also folded into constant
expressions.

## Reading statics

- Reading a static variable through an object (`obj.static_var`) reads its global slot directly
  without evaluating the object expression at all, so neither DreamMaker nor dmasm runs code in it
  (such as a call with side effects).
- In a chain, the last `::` before any safe access that reads a static or const variable is read
  alone, and DreamMaker omits the code before it. For example, `/type::a::b` (with `b` static)
  reads `b`'s slot without evaluating `/type::a`.
- When a field or call follows a `::` static (including after `?.`, as in `a::s.g()`), DreamMaker
  reads the static into the cache and continues from it. For a call, it saves the cache around the
  arguments so the call goes to the object the static held before the arguments ran, even if an
  argument assigns to the static. A static reached with `.` (`a.s.g()`) is read when the call
  instruction runs, after the arguments, so such an assignment changes which object is called.
  dmasm matches both.
- A static variable of `src`'s type named alone, followed by a field or call, is reached through
  `src`: `cache = src; cache = global(x); ...`.
- Unlike a plain read, `initial()` and `issaved()` on a non-safe `::` static (such as
  `initial(a.o::n)` or `issaved(a::n)`) first evaluate the expression before `::` into the cache.
  When a call precedes `::` (`initial(mk()::n)`, `issaved(mk()::n)`), the static is resolved
  through the call's declared return type (`global("n")`). For `::` statics inside safe chains, see
  [cache use and typing in `?.` and `?:` chains](0003-safe-navigation-chains.md).

## Changing statics

When a `::` static variable itself is changed in place (with prefix or postfix `++` or `--`, `&`, or
any assignment operator other than `=`), DreamMaker first evaluates the expression before the last
`::`, stores its value in the cache, and then operates on the static's global slot. Any call in that
expression therefore runs, and DreamMaker performs this evaluation even when the expression is a
plain variable or a type path. After a `?.`, the evaluated expression is the part between the `?.`
and the `::`, starting from the object that `?.` tested. Plain `=` and `del` skip the expression the
same way a read does. Before BYOND build 516.1668, dereferencing a `::` static with `*` evaluates
the expression before `::` the same way (see [compiling `&` and `*` pointers](0028-pointers.md) for
the 516.1668 change).

For a non-static `::` variable, in-place updates (`++`, `--`, augmented assignments, `||=`, `&&=`,
and `:=`) modify the receiver's own variable (`Inc cache["v"]`, `AssignInto cache["v"]`, and the
like) whether written on a variable, after `.`, through `?.`, after a `::` static (`a::s::v++`
loads `global("s")` into the cache first), or after a type path (`/datum/w::v++` loads `/datum/w`
into the cache first), even though a plain read (`a::v`, `/datum/w::v`) returns its declared default
value. dmasm reproduces this behavior and warns with `ByondScopedVariableUpdate` for every such
update. For `:=` through `?.` (`a?.o::v := 1`), DreamMaker also restores the cache to an earlier
object and writes `a.v`, while dmasm writes the target in the source (`a.o.v`) and additionally
warns with `ByondSafeAssignIntoTarget` (see
[cache use and typing in `?.` and `?:` chains](0003-safe-navigation-chains.md)). Both DreamMaker and
dmasm refuse plain `=` (`a::v = 1`, `a?.o::v = 1`) on a non-static `::` variable.

## Unfolded const reads and defaults

- A bare const chosen by `&&`, `||`, or `? :` is read from its global slot (`7 && CONST` reads
  `CONST`), and a const read alone at the end of a chain is read from its global rather than
  folded. Folding either would change the bytecode.
- In a global proc, bare `vars` is the built-in `global.vars`, which is declared const with no
  foldable value. Matching DreamMaker, dmasm reads its global slot (`GetVar global("vars")`) rather
  than folding it to `null`.

## Writing a const

DreamMaker refuses any assignment operator, `++` and `--`, use as a `for` loop variable, `&`, and
`*` on a const variable or on `global.vars` (including bare `vars` in a global proc). Indexing
remains allowed (`global.vars["gv"] = 2`, `a::cl[1] = 2`).

dmasm refuses the same operations on any global slot whose declaration is const (a user const on a
type or global, a local const, a `var/static/const` local, and `global.vars`), reporting "expected
an assignable expression". The check matches the exact slot by name and its number in the proc, so
a static local and a const local with the same name in sibling blocks both compile.

An object's built-in consts are fields rather than global slots, and writes to them report
`CompileError::ConstantWrite`. Indexing a constant field, writing a field of it, or calling its
procs remains allowed (for example `world.contents[1] = x`). dmasm refuses writes to built-in const
fields with two checks:

- **By declaration.** Refuses a field whose declaration on the receiver's declared type is a
  built-in `const`, provided the receiver has a declared type and the field does not immediately
  follow a list index. This covers bare writes in a type's proc and `.`, `?.`, and `:` accesses on
  typed receivers.
- **By name.** Refuses any field name for which at least one type outside the root and `/callee`
  declares a built-in `const` and no such type declares a non-`const` variable, regardless of
  receiver. `VisitingOrder` computes this set once per object tree. Root variables are skipped
  either way, and a `const` declared in code does not count as writable. This check covers writes
  the declaration check cannot see: untyped `:`, `?:`, `.` after a list index, and `:` on a type
  that does not declare the name (such as `u:cpu = 1`).

`/callee` is left out of the by-name set because DreamMaker's untyped search does not reach
`/callee` (it builds `u:name = 1` and refuses `u:proc` as undefined). On typed receivers (`callee`,
`caller`, or `var/callee`), the declaration check still refuses writes to the eight `/callee`
variables declared const (`name`, `line`, `file`, `desc`, `category`, `invisibility`, `caller`, and
`type`) on BYOND build 516.1689 while allowing `args`, `src`, `proc`, and `usr`. BYOND build
515.1637 has no `/callee` type and refuses `callee`, `caller`, and `var/callee` as undefined.

Because `?:` always resolves its field by the untyped search even on a typed receiver, a name
declared writable on another type remains writable through `?:` and untyped `:` (for example
`world?:view = 1`, while `world?.view = 1` is refused by declaration). As a deliberate leniency,
dmasm accepts untyped writes to `address`, `byond_version`, and `byond_build` (including
`c?:address = 1`), which DreamMaker refuses: `/world` declares `address` writable and `/savefile`
declares `byond_version` and `byond_build` writable, and the order in which DreamMaker's untyped
search chooses among built-in types is not known, so dmasm accepts them rather than risk refusing
valid code.

In-place writes through a non-static `::` variable (including after `?.`, matching DreamMaker
516.1689) use both built-in const checks. `del` of a field writes `null` back only when both checks
find the field writable, matching DreamMaker.

In debugger expressions, the by-declaration check (`procs::field_of`, `constant_below`) refuses a
write only when every subtype of the receiver's declared type also declares the variable as a
built-in `const`, so writes such as `world.cpu = 1` are refused while writes through a type with a
writable subtype are left to BYOND's runtime check. The by-name check is restricted to `/datum`'s
built-in constants (`type`, `parent_type`, and `vars`), because debugger expressions compile against
built-in types only and frame values (`src`, locals, and arguments) are untyped. Applying the full
by-name set would refuse writes to user variables that share a built-in constant's name (such as
`area`, `turf`, or `port`). Other untyped writes are left to BYOND's runtime check as well.

DreamMaker refuses writes to `loc`, `x`, `y`, and `z` on `/atom`, `/turf`, and `/area` (and
`pixloc` on BYOND build 516.1689, whereas 515.1637 has no `pixloc`), while allowing them on
`/atom/movable`, `/obj`, and `/mob`. SpacemanDMM expresses this in the built-in type tree by
declaring all five `const` on `/atom` and redeclaring them without `const` on `/atom/movable`, so
the declaration check resolves them directly without a separate type-and-name list in dmasm.
Because `/atom/movable` declares them writable, untyped `?:` writes (such as `t?:x = 1` on a
`/turf`), `del` write-back through `?:`, and debugger-expression writes through a value typed
`/atom` (such as `usr.loc.x = 5`, where `usr.loc` may be movable at runtime) remain allowed.

## Applies to

- `dmasm/compiler/src/compiler/builtin_procs.rs`: `initial_static_field` and the `initial()` and
  `issaved()` arms of `emit_code`
- `dmasm/compiler/src/compiler/procs.rs`: `VisitingOrder`, `is_global_member`,
  `last_scoped_static`, `const_lookup`, `is_const_global`, `is_builtin_const_var`, `field_of`,
  `constant_below`
- `dmasm/compiler/src/compiler/follow.rs`: the `Field` and `StaticField` arms of the chain,
  `rewrites_scoped_static`, `scoped_static_receiver`, `updates_scoped_variable`,
  `warn_scoped_variable_update`
- `dmasm/compiler/src/compiler.rs`: static and scope handling in `Compiler::emit_expr`,
  `Compiler::is_writable`, `Compiler::refuse_constant`, `Compiler::is_constant_field`
- `dmasm/compiler/src/compiler/fold.rs`: `constant`
- `dmasm/compiler/src/compiler/statements.rs`: the `var` statement, `emit_safe_chain_write`,
  `check_written_fields`, `scoped_constant`, `clears_place`, `emit_safe_clear`,
  `ends_at_constant_field`
- `dmasm/compiler/src/compiler/chain_builder.rs`: `Field`
