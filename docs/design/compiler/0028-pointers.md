# Compiling `&` and `*` pointers

dmasm compiles `&` and `*` to match the target BYOND build, with deliberate exceptions where
DreamMaker drops an index, operates on whatever object the cache already holds instead of loading
the receiver, or turns `*(&x)` and related `&` forms into a bad-pointer error. For `*` applied to a
safe navigation chain, see
[cache use and typing in `?.` and `?:` chains](0003-safe-navigation-chains.md).

## Parentheses, fields, and cache reuse

- `&(x)` compiles as `&x`, and `*(p)` compiles as `*p`.
- For `&t.v` and `*t.v` (including longer chains such as `*a.o.v`, `*src.v`, and bare `*v` in a
  type's proc), DreamMaker evaluates the receiver into the cache and applies `&` or `*` to the final
  field only (`cache = t; &cache["v"]` and `GetVar cache = arg(0); *cache["v"]`).
- After a one-level dereferenced read from a variable (`GetVar cache = arg(0); *cache["v"]`),
  DreamMaker retains what the cache holds, so a subsequent `*a.v = 2` writes `SetVar *cache["v"]`
  without reloading `a`. After dereferencing a deeper chain (`*a.o.v`) or a chain starting from the
  cache itself (`cache = cache["o"]; *cache["v"]`), DreamMaker forgets the cached object, so the
  next access through the same chain reloads it in full.
- For `||=` and `&&=` on a dereferenced field (`*a.v ||= 1`, `*a.v &&= 1`, and
  `var/r = (*a.v ||= 1)`), from BYOND build 516.1668 the write after the test reloads the whole
  chain (`SetVar cache = arg(0); *cache["v"]`), even for a one-level chain. When the right-hand side
  reads the cache (such as `*a.v ||= b.x`, `*a.o.v ||= b.o.x`, `*a.v ||= b.g()`, `*a.v &&= b.o.x`,
  `var/q = (*a.o.v ||= b.o.x)`, `return (*a.v &&= b.g())`, or `*v ||= x` in a type's proc),
  DreamMaker wraps the right-hand side in `PushCache` and `PopCache` so the following write still
  finds its own object in the cache. A pointer in a variable (`*p ||= b.x`) is not wrapped.
- Deliberate exception: before BYOND build 516.1668, DreamMaker compiles in-place updates of `*a.v`
  (`*a.v += 1`, `(*a.v)++`, `++*a.v`, `*a.o.o.v -= 1`, `*a.v ||= 1`, `*a.v &&= 1`, `*a.v := 1`,
  `var/r = (*a.v ||= 1)`, `var/r = (*a.v += 2)`, and implicit `src` forms such as `*v += 1`)
  without loading the receiver into the cache first (`AugAdd *cache["v"]`), operating on whatever
  object the cache happens to hold. dmasm loads the receiver (`AugAdd cache = arg(0); *cache["v"]`)
  and emits the BYOND bug warning `ByondDerefUpdateReceiver`.
- Dereferencing a value on the stack, or a variable that cannot be written (such as the `&x` in
  `*(&x)`), first stores it in `cache_key` and reads through `cache_key`.

## Computed places and `::` variables

For `*` on a `::` static (`*a::sv`, `*a.o::sv`, `*/datum/w::sv`, `*mk()::sv`), a non-static `::`
variable (`*a::v`, `*a.o::v`, `*mk()::v`, `*/datum/w::v`, `*a?.o::v`), or a field reached through a
call, list element, or `::` static (`*a.g().v`, `*mk().v`, `*a.l[1].v`, `*a::s.v`, `*a.o::s.v`,
`-*a.g().v`), compilation follows the target BYOND build:

- From BYOND build 516.1668, DreamMaker reads the place as a value, stores it in `cache_key`, and
  dereferences through `cache_key` (`GetVar ...; SetVar cache_key; GetVar *cache_key`, and
  `SetVar *cache_key`, `AugAdd *cache_key`, or `Inc *cache_key` for writes). For a non-static `::`
  variable, that read uses `initial()` to get the default value (restoring the cache before
  dereferencing `cache_key` in `*a?.o::v`), and dmasm emits no warning.
- Before 516.1668, DreamMaker compiles a `::` static by evaluating the expression before `::` into
  the cache first (`GetVar arg(0); SetVar cache; GetVar *global("sv")`), following the rule under
  "Changing statics" in
  [reading static and const variables from global slots](0004-statics-and-consts-are-read-from-global-slots.md).
  For a non-static `::` variable, DreamMaker dereferences the object's or type's own variable
  instead of its default (`GetVar *cache["v"]` or `SetVar *cache["v"]`, calling `mk()` first in
  `*mk()::v` and loading `/datum/w` into the cache in `*/datum/w::v`). dmasm reproduces this
  behavior for reads and writes (`*a::v = 1`, `*/datum/w::v = 1`, `*a?.o::v = 1`) and emits the
  BYOND bug warning `ByondScopedVariableDeref`. Fields reached through a computed receiver are
  dereferenced in place.

DreamMaker refuses `*a::sv += 1`, `(*a::sv)++`, `*a::v += 1`, `(*a::v)++`, `*a?.o::v += 1`,
`(*a?.o::v)++`, `*a?.o::v ||= 1`, `*a.g().v += 3`, and `(*a.g().v)++` before 516.1668, refuses
`*a::sv = 1`, `*a::v = 1`, `*/datum/w::v = 1`, `*a?.o::v = 1`, `*a.g().v = 3`, and `*mk().v = 1` in
516.1668–516.1672, and refuses `*a::s.v = 1`, `*a.l[1].v = 3`, and `*a::s.o.v = 1` before 516.1673.
Both DreamMaker and dmasm refuse `&a::v` on a non-static `::` variable on every build.

## Unary operators under `*`

DreamMaker omits unary operators written directly under `*` depending on the BYOND build:

- **From BYOND build 516.1668:** `*X++` and `*X--` compile as a plain read of `*X` without
  incrementing or decrementing `X` only when `X` is a variable or a chain of plain fields from a
  variable (`*p++`, `*a.v++`, `*a.o.v--`, `*src.v++`, `*v--` in a type's proc, `*sv++`, `*a.sv++`,
  and `*gp++`). When anything before the last field is a call, list element, `::` static, safe
  access, or parentheses, DreamMaker keeps the operator (`*a.g().v++`, `*l[1].v++`, `*a.l[1].v++`,
  `*mk().v++`, `*a::s.v++`, `*a.o::s.v++`, `*a.g().o.v++`, `*o.g().v--`, `*a?.o.v++`, `*(p)++`,
  `*((p))++`, `*(a.v)++`, `*(a).v++`, `*(a.o).v++`, `*(a::sv)++`, `*(l[1])++`, as well as `*l[1]++`
  and `*a::sv++`), emitting `PostInc ...; SetVar cache_key; GetVar *cache_key` to increment first
  and dereference the old value.
- **Before BYOND build 516.1668:** DreamMaker omits every unary operator written directly under `*`,
  including nested runs and parentheses: `*p++`, `*++p`, `*--p`, `*-p`, `*!p`, `*~p`, `*++a.v`,
  `*--l[1]`, `*++a::sv`, `*-a.v`, `*(p++)`, `*(-p)`, `*(++p)`, `*(a.v--)`, `*(l[1]++)`, `*-(-p)`,
  `*(-p)++`, `*-*p` (dropping the inner `*` as well), and `*(*p++)` all read plain `*p` (or `*a.v`,
  and so on). When `-`, `!`, or `~` is omitted under `*`, DreamMaker also omits the `null` tests of
  `?.` accesses in the operand (`*-a?.v` and `*!a?.o.v` read `*a.v` and `*a.o.v` without a `null`
  test). When only `++` or `--` is omitted (`*a?.v++`, `*++a?.v`, `*(a?.v++)`), the `null` tests
  stay. For `*-a?.v` and `*!a?.o.v`, dmasm emits `GetVar cache = arg(0); *cache["v"]` where
  DreamMaker emits `GetVar arg(0); SetVar cache; GetVar *cache["v"]`, which runs the same way.

dmasm reproduces every operator DreamMaker omits on the target build (except the `&` forms and the
pre-516.1668 safe-chain forms below) so hot reload does not alter execution. It emits the BYOND bug
warning `ByondDerefDropsOperator` whenever it omits an operator.

Deliberate exception: before 516.1668, DreamMaker compiles `*(&x)` and `*&x` as `*x` (and drops `-`
in `*-&x` while keeping `&`), dereferencing `x`'s value and failing with `"bad pointer"` unless `x`
holds a pointer. dmasm reads `x` instead and warns `ByondDerefOfReference`.

Deliberate limits (refused as unsupported, see
[refusing cursed DM code as unsupported](0037-cursed-code-is-unsupported.md)):

- Before BYOND build 516.1668, DreamMaker compiles `&*a.v` by leaving out the `&` and reading
  through whatever the cache last held, and compiles `initial(*a.v)` and `issaved(*a.v)` by
  leaving out `initial()` and `issaved()` (reading `*p` directly or dereferencing through whatever
  the cache last held). dmasm refuses both forms before 516.1668.
- From BYOND build 516.1668, DreamMaker compiles `*(-p)++`, `*++(-a?.v)`, and `*(-a?.v)++` by
  omitting the inner unary operator and any `?.` `null` tests, incrementing the inner variable
  directly before dereferencing. dmasm refuses these forms from 516.1668.
- Value-used assignments to a dereferenced unary expression over a safe chain (`(*-a?.v = 2)`,
  `(*-a?.v ||= 2)`): before 516.1668 DreamMaker drops the operator and `null` test (or refuses
  `||=`), and from 516.1668 it dereferences the negated or inverted value through `cache_key`.
  dmasm refuses these forms.

Not reproduced before BYOND build 516.1668: when `-`, `!`, or `~` is omitted under `*` and the
operand has more than one `?.`, a list element after `?.`, or a safe index (`*-a?.o?.v`,
`*-a?.o.o?.v`, `*-a?.l[1]`, `*-a?[1]`, `*-l?[1]`), DreamMaker restores the cache to the first object
(`PushCache ... PopCache`) and reads `v` from `a` in `*-a?.o?.v`, while dmasm reads `a.o.v` (the
place written in the source). The same holds for `*-(a?.v++)`, where DreamMaker also omits the
`null` test inside the parentheses and dmasm keeps it. For these forms, `ByondDerefDropsOperator`
uses a different ending that does not claim to reproduce DreamMaker.

## List elements

An evaluated list element (`EvalKind::ListRef`) puts the index on top of the stack and the list
beneath it. Code consuming `EvalKind::ListRef` depends on this stack order.

Deliberate exception: from BYOND build 516.1668, DreamMaker leaves out the index of a `*p[i]` read
in the same way as a write. dmasm keeps the index and warns `ByondPointerIndexDropped`. Loop
variables are different: a dereferenced list element as a loop variable is unsupported (see
[type filters and place variables in `for` loops](0024-for-list-loops.md)).

## Applies to

- `dmasm/compiler/src/compiler.rs`: `EvalKind::ListRef`, `is_variable`, and the parenthesis case in
  `Compiler::emit_expr`
- `dmasm/compiler/src/compiler/assignment.rs`: `emit_assignment`, `emit_value_assignment`
- `dmasm/compiler/src/compiler/builtin_procs.rs`: `initial()` and `issaved()` dereference refusal
- `dmasm/compiler/src/compiler/follow.rs`: `rewrites_scoped_static`, `scoped_static_receiver`,
  `receiver_in_cache`
- `dmasm/compiler/src/compiler/procs.rs`: `track_cache_inner`
- `dmasm/compiler/src/compiler/unary.rs`: `emit_single`, `at_last_field`, `is_dereference`,
  `as_dreammaker_dereferences`, `refuse_unsupported_deref`, `is_deref_unary_safe`,
  `has_postfix_under_deref`, `warn_made_pointer`, `warn_deref_update_receiver`
- `dmasm/compiler/src/target.rs`: `derefs_made_pointer`, `drops_pointer_index`,
  `derefs_computed_place_value`, `keeps_operators_under_deref`, `loads_deref_update_receiver`
