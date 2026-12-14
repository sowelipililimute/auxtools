# Type filters and place variables in `for` loops

DreamMaker compiles `for` loops with iterator type filters, conditional `istype()` checks, and
stores to assignable places, with distinct rules for range and key-value loops. The unsupported
refusals below are deliberate limits (see
[refusing cursed DM code as unsupported](0037-cursed-code-is-unsupported.md)).

## Type filters and `istype()` checks

BYOND's list iterator accepts a type filter (`mob`, `obj`, `turf`, `area`), and DreamMaker adds an
`istype()` check inside the loop when the filter cannot express the declared type alone.

- The filter comes from the loop's `as` types, else the variable's `as` types, else the declared
  type's kind (`/atom/movable` gives `mob` and `obj`, `/atom` gives all four, and non-atom types
  give none). DreamMaker truncates `for`-loop `as` filters to 16 bits, dropping `command_text`
  (`0x10000`) and `color` (`0x20000`) (see `docs/dmasm-specification.md`, "Type filter").
- When the filter comes from the declared type's kind, an `istype()` check also tests the declared
  type, except for `/mob`, `/turf`, and `/area` (DreamMaker keeps the check for `/obj`).
- For a type path containing any `list` segment (`var/list/mob/x`, `var/mob/list/x`), the element
  type is the path without `list`. The filter uses the element type, and the check tests it (or
  `/list` when there is no element type or it is `/mob`, `/turf`, or `/area`). Without `in`,
  `for (X)` iterates over instances of the check type (`PushVal TYPE; IterLoad 5`) even when the
  element type gives a filter (`var/list/obj/x; for (x)` iterates over `/obj`).
- `/world` and lists of `/world` (`var/list/world/x`) get no filter and no `istype()` check.
- Only a name followed by `.` or `:` fields (`a.n.o`, `a:o`, `global.x.o`, `src.o`) is typed. Any
  place whose chain before the last field has a proc call (`a.g().n.o`), list element (`q[1]:o`),
  leading parentheses (`(a).o`), `::` static (`a::sd.o`), or non-name start (`locate(/datum/d):o`)
  is untyped (`is_untyped_place`) and gets no filter or `istype()` check.
- For a `:` field on an untyped receiver or a typed receiver lacking the field (`a:dir`,
  `world:dir`), DreamMaker resolves a declaration of that name (checking subtypes of a typed
  receiver first). dmasm resolves both the same way in `colon_declaration`, taking what its untyped
  `:` lookup (`colon_var`) finds under DreamMaker's declaration order: user declarations beat
  engine types (`/atom`, `/mob`, `/world`, `/client`, `/list`, and `/savefile`) but not types from
  `stddef.dm`, and multiple declarations resolve in DreamMaker's type order. `COLON_LOOP_TYPES`
  overrides the four built-in names where that lookup selects a different declaration than
  DreamMaker's loop type: `contents` (`/list`), `dir` (untyped), `loc` (`/atom`), and `mob`
  (`/mob`, where the lookup finds `world.mob`).
- Key-value loops (`for (K, V in L)`) apply these rules to keys, including pre-declared keys, `usr`,
  and `src`.

Where DreamMaker's loop type for a built-in variable differs from SpacemanDMM's declaration (such as
atom `contents` as `/list`, or untyped `icon`, `world.mob`, and `sound.atom`), `BUILTIN_LOOP_TYPES`
overrides only SpacemanDMM's built-in declarations, never user-declared fields or shadowing `static`
locals. Built-in `appearance` (`/image`), `transform` (`/matrix`), and `particles` (`/particles`)
loop over the whole world with an `istype()` check when given no `in` list rather than over datum
instances. Bare `usr` (`/mob`), `args` (`/list`), and `src` (the proc's owner type, or untyped in a
global proc) use their implicit types only when unshadowed. Chained fields (`x:args`, `l[1]:usr`)
and shadowing locals, arguments, or `static` locals keep their own declarations.

## Place loop variables

DreamMaker accepts any assignable place (fields, `::` statics, list elements, `global.x`, `*a`, and
parenthesized places) as a loop variable, storing each item with the `=` store and cache rules (the
cache stays populated after an `istype()` check in `for ... in` and key-value loops) and using the
place's declared type for the filter and `istype()` check. It also accepts `null` and `(null)` (see
[null as a variable](0029-null-is-a-var.md)), which dmasm allows only as a loop variable while
refusing direct assignments and updates (`null = x`, `null += 1`, `null++`).

Dereferenced list elements (`*l[1]`, `*a.l[1]`, `*(a.l[1])`) as a loop variable in any loop form
(`for ... in`, range, or either part of key-value) are unsupported: from BYOND build 516.1668
DreamMaker leaves out the index, and before it, the code that evaluates the element. Also
unsupported on every build are `*..()` as a loop variable (DreamMaker 516.1667 stores to
`*dynamic_proc("Call")`), and before 516.1668, `*` of anything other than a name followed by fields
(`.`, `:`, `?.`, `?:`) as a loop variable, such as `*length(l)` or `*pick(l)` (DreamMaker 516.1667
stores through the call's first argument, `*l`). `var/static` and `var/const` declared as a loop
variable (`for (var/static/q in 1 to 3)`, `for (var/static/q in l)`, or in a key-value loop) are
unsupported: DreamMaker 516.1689 stores into the static's global slot and refuses `var/const`.

With no `in` list and no `as` type, `for (X)` loops over the world only when `X` is a variable or a
`.` or `:` field chain starting at a variable (`b`, `(b)`, `global.x`, `::x`, `a.n.y`, `a:y`,
`usr.name`, `src`, `null`). For any other place (`l[1]`, `*b`, `a::s`, `f().y`, `a?.y`), or any
other non-literal expression such as operators (`a + 1`, `1 + 1`, `"a" + "b"`), `?:`, `to`
(`for (a to b)`), assignments (`for (a = 1)`, `for (a += 1)`), or calls, DreamMaker and dmasm emit
no code at all, body included. A `var/` that the expression starts with is still declared and set to
`null` (`for (var/x = 1)`, `for (var/x to 3)`). An `as` type restores the world loop for other
places (`for (l[1] as anything)`, `for (*b as mob)`), while non-place expressions are refused ("bad
assignment") whenever `in` or `as` is present.

Safe-access loop variables (`?.`, `?:`, or `?[`) reuse `del PLACE`'s safe-store sequence with the
item from `IterNext` on the stack (see [safe navigation chains](0003-safe-navigation-chains.md)),
skipping the store when a receiver is `null`. They get no declared-type filter or `istype()` check
(an explicit `as` type still sets the filter), and dmasm refuses them whenever it refuses
`PLACE = null`. Dereferenced safe increments, decrements, and nested dereferences as loop variables
(`for (*a?.v++ in L)`, `for (*(*a?.v) in L)`) are unsupported: DreamMaker skips storing through the
pointer on `null` without popping the item pushed by `IterNext`.

On every build and in every loop form, DreamMaker and dmasm (`refuse_dereferenced_proc_call`) refuse
`*` of a user-defined proc call (`*h(a)`, `*global.h(a)`), a `.name()` call without a parenthesized
receiver (`*a.g()`, `*a:g()`, `*l.Copy()`), or `.()` ("cannot assign a proc!" or "invalid
variable"). This rule does not refuse built-in proc results (`*length(l)`) or `*(a).g()`.

## Range loops

DreamMaker omits a range loop's `step` when its constant value is `1` (`step 1`, `step 1.0`,
`step (1)`, or a named constant equal to `1`), emitting `Check2Numbers` and `ForRange`, while
keeping steps such as `0`, `-1`, and `2`.

DreamMaker reads a single term after `step`: a literal (a negative number such as `-1` counts, but
not `- 1` or `-s`), a name, `.`, `src`, `global.x`, a path, a string (including strings with
embeds), or a parenthesized expression, with field, index, call, and safe-access follows. It refuses
operators before or after the term, global proc calls (`f(1)`), built-ins (`list(1)`, `abs(s)`,
`new`), and two indexes or calls in a row after a name (`l[1][2]`, `d.g()[1]`, `l[1]++`). The parser
enforces these rules, and `refuse_step_dreammaker_misreads` refuses three DreamMaker quirks on
accepted steps as unsupported:

- **Dropped trailing suffix:** When the term is a name or literal with plain `.` or `:` fields that
  ends in an index, `++`, or `--` (`step l[2]`, `step d.n[1]`, `step s++`, `step "ab"[1]`),
  DreamMaker drops the trailing suffix and steps by the preceding value. Safe access, parentheses,
  an embedded string, `::`, or a field after the index keep the whole term (`l?[2]`, `(l)[1]`,
  `l[1].n`).
- **Trailing proc call:** The same form ending in a proc call (`step a.g()`, `step a:g()`,
  `step ..()`, `step .()`) reads the proc without calling it, which crashes DreamDaemon.
- **Assignment after `step`:** An assignment after the term (`step s = 2`, `step d.n += 1`) in a
  loop written with `=` causes DreamMaker to omit the loop. In a loop written with `in`, DreamMaker
  and the parser refuse it.

Range loop variables needing no code before the store (variables, field chains from a variable, `::`
statics written directly, `global.x`, `null`, and from BYOND build 516.1668 `*` on a field chain)
compile normally as the variable operand of `ForRange` or `ForRangeStep`, following the `=` cache
rule. A place that needs code before the store (a list element `l[1]`, a call result `f().y`, a
non-static `a::y`, a static reached through `::` such as `a::sd.y`, a sized declaration `var/L[3]`,
and before 516.1668 a field chain under `*` such as `*a.y`, via `keeps_loop_variable_deref_chain`)
is unsupported: DreamMaker leaves that code out and stores through whatever the cache last held
(`l[1]` can fail with "bad index", `f().y` skips calling `f`, non-static `a::y` omits loading `a`,
and before 516.1668 `*a.y` stores through `*cache["y"]`). `place_var_without_its_code` emits the
place speculatively and refuses it when that emits any code.

After storing each counter, DreamMaker runs an `istype()` check whenever the declared type needs one
by the `for ... in` rule (with no filter), skipping `/mob`, `/turf`, `/area`, `::` statics
(`a::sd`), and loops with an `as` type (`for (a.n as num in 1 to 3)`), and keeps the cache.

Before 516.1668, range variables additionally refuse (`refuse_dereferenced_call`, "bad variable")
any `*` place other than `*..()` that is not a name followed by fields with at most one trailing
list element (such as built-in proc results, `*(a).g()`, `*(a.g())`, `*new`, `*list()`, or a call or
list element before the last field).

Safe access anywhere in a range variable (`?.`, `?:`, or `?[`) is unsupported: written with `=`,
DreamMaker omits the loop, body included, and written with `in`, it stores into the place starting
from its first safe link without evaluating anything before it.

## Key-value loops

Key-value loops (`for (K, V in L)`, BYOND 516 only) accept assignable places and `null` for both key
and value, storing the value first (`KeyValueIter`, loading `a` into `cache` first for `a::s`) and
then the key like a `for ... in` item. From BYOND build 516.1670 (`evaluates_key_value_value_place`),
DreamMaker evaluates the value place. Before 516.1670, a value place that needs code before the
store is unsupported under the same `place_var_without_its_code` check as range loops.

Key-value values share the pre-516.1668 `*` refusal with range loops. Safe-access keys use the
`for ... in` safe-store path, while safe-access values (`?.`, `?:`, or `?[`) are unsupported because
DreamMaker emits no `null` test and writes into an earlier object (`a?.n?.y` writes `a.y`, and
`a?.l[1]` writes `a[1]`).

## Sized declarations in `for` headers

In a `for` statement's header, `var/L[sizes]` declares `L` (initialized to `null`) and treats
`L[sizes]` as the place (`element_of`), evaluating the sizes as indexes at each store rather than
allocating a list:

- `for (var/L[3] in a)` stores each item into `L[3] = item` (so a non-empty list fails at run time
  because `L` is `null`), with no type filter or `istype()` check regardless of the declared type
  (`var/obj/L[3]`).
- `for (var/L[3])` declares `L` and emits no further code.
- `for (var/L[3] = 1 to 2)` is a range loop over the computed place `L[3]` and is unsupported under
  the range rule above.
- `for (var/L[3], w in a)` uses `L[3]` as the key.
- In a three-part `for`, `var/L[3]` reads and discards `L[3]`, and `var/L[f()] = x` assigns
  `L[f()] = x`.

An empty size (`var/L[]`) is refused in a `for` header.

## Applies to

- `dmasm/compiler/src/compiler/statements.rs`: `ForList`, `ForRange`, and `ForKeyValue` arms of
  `emit_statement_inner`, `loop_type`, `BUILTIN_LOOP_TYPES`, `is_untyped_place`,
  `colon_declaration`, `COLON_LOOP_TYPES`, `loop_input_filter`, `loop_filter`, `element_filter`, `is_list_path`,
  `is_var_chain`, `declare_place_root`, `refuse_step_dreammaker_misreads`,
  `refuse_static_loop_variable`, `refuse_dereferenced_loop_place`, `element_of`, `emit_store`,
  `loop_var`, `emit_safe_loop_store`, `emit_safe_store`, `place_var_without_its_code`,
  `place_var_unevaluated`, `refuse_dereferenced_proc_call`, `refuse_dereferenced_call`,
  `loop_target`
- `dmasm/compiler/src/compiler/procs.rs`: `declared_type_path`, `declared_member`
- `dmasm/compiler/src/target.rs`: `keeps_loop_variable_deref_chain`,
  `evaluates_key_value_value_place`
