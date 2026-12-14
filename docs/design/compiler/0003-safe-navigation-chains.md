# Cache use and typing in `?.` and `?:` chains

A safe access (`a?.b` or `a?:b`) tests its object for `null` and skips the rest of the expression
when it is `null`. DreamMaker compiles safe chains with the following cache and typing rules, which
dmasm matches:

- Each `?.` starts a new chain from the cache.
- DreamMaker ignores the declared type before `?:`. The field or call after `?:`, and every segment
  of a safe write starting with `?:`, is looked up untyped using the `x:name` rules in
  [chain lookup of variables and procs](0006-chain-lookup-of-vars-and-procs.md).
- When a safe chain reaches a static variable through `::`, DreamMaker reads that static alone and
  omits the code between the `?.` and the `::`, for both reads and writes through the chain. The
  exception is changing the static itself in place, described under "Changing statics" in
  [reading static and const variables from global slots](0004-statics-and-consts-are-read-from-global-slots.md).
- On an in-place change of a `::` static after `?.` (such as `a?.o::n += b.x`), DreamMaker evaluates
  the code between `?.` and `::` after the value, from whatever the value left in the cache (`b.o`).
  dmasm diverges by restoring the cache first so it evaluates `a.o`, and warns
  `ByondSafeChainReceiver`. When the static is read alone, nothing after the value reads the cache,
  and neither compiler restores it.
- From BYOND build 516.1685, `a?.L[k] += v` restores the cache after the right-hand side. Earlier
  builds read the list from whatever the right-hand side left in the cache. dmasm follows the
  target build.
- Value unary operators (`-`, `!`, `~`) always run after the safe chain's end label, so they apply
  to `null` when the chain stops (yielding `0`, `1`, and `16777215`), including outside `++`, `--`,
  and `*` (`-a?.v++`, `!++a?.v`, `-*a?.v`). Only `++`, `--`, and `*` run inside the `null` skip.

## Dereferencing a safe chain

When `*` applies to a safe chain (`*a?.v`, `*a?.o.v`, `*a?.l[1]`), DreamMaker places the dereference
inside the `null` skip, so a `null` receiver yields `null` on a read and skips writes (`=`, `+=`,
`++`, `--`, `||=`, `&&=`, and bare statements such as `*a?.v;`) rather than raising `"bad pointer"`.
Any unary operator outside the dereference (`-*a?.v`, `-*a?.g()`) runs after the chain.

- **Value-used `||=` and `&&=`:** Value forms (`var/r = (*a?.v ||= 2)`, `if(*a?.v ||= 2)`,
  `return (*a?.o.v ||= 2)`, `return (*a?.sv ||= 2)`) dereference the target (`GetVar *cache["v"] ...
  SetVarExpr *cache["v"]`). For a chain of more than one field, the write reloads the whole chain
  (`SetVarExpr cache = cache["o"]; *cache["v"]`).
- **Chain ending in a call:** From BYOND build 516.1668, `*` on a safe chain ending in a call
  (`*a?.g()`, `*a?.o.g()`, `*a?.o?.g()`, `*a?.g()?.g()`, `-*a?.g()`, `*a.o?.g()`, `*src?.g()`, as
  well as `*a?.g() = 1` and `*a?.g() += 1`) runs the call, restores the cache, stores the result in
  `cache_key`, and dereferences `cache_key` before the end label (`Call ...; PopCache; SetVar
  cache_key; GetVar *cache_key; L0:`). DreamMaker before 516.1668 refuses these forms.
- **Increment, decrement, and nested `*` under `*`:** From BYOND build 516.1668, forms such as
  `*a?.v++`, `*a?.o.v++`, `*a.o?.v--`, `*a?.o::sv++`, `*a?.sv++`, `*a?.l[1]++`, `*l?[1]++`,
  `*a?[1]++`, `*++a?.v`, `*--a?.v`, `*(a?.v++)`, `*++(a?.v)`, `*(a?.v)++`, `*(*a?.v)`, and
  `*(*(*a?.v))` run the inner change or dereference inside the `null` skip, restore the cache (or
  restore after `SetVar *cache_key` for plain `=`), and dereference the result through `cache_key`
  for reads, bare statements (with `Pop` inside the skip and `SetCachePopJmpIfNull`), assignments
  (`=`, `+=`, `||=`, `&&=`), and outer increments (`(*a?.v++)++`). When a plain `=` right-hand side
  touches the cache (`*a?.v++ = b.v`), DreamMaker increments `b.v` instead of `a.v`. dmasm restores
  the cache before the increment and warns `ByondSafeChainReceiver`. Before 516.1668, the inner
  operator is omitted (see [compiling `&` and `*` pointers](0028-pointers.md)).

Cache restoration (`PopCache`) and target encoding change at BYOND build 516.1668, and dmasm matches
the target build:

- **Plain-field last segment:** From 516.1668, the cache is restored after the dereferencing
  instruction (`PushCache; GetVar *cache["v"]; PopCache`). Before 516.1668, it is restored before
  the dereference (`PushCache; PopCache; GetVar *cache["v"]`), except for plain `=`, which restores
  after the write on every build. A value-used `=` (`var/r = (*a?.v = 2)`) emits `PushTop` then
  `SetVar *cache["v"]`.
- **List element:** Plain `=` restores the cache after the write on every build (from 516.1668 as
  `GetVar cache["l"]; PushInt 1; ListGet; SetVar cache_key; SetVar *cache_key; PopCache`, and before
  516.1668 as `SetVar cache_key; SetVar cache; SetVar *cache[cache_key]; PopCache`), and a
  value-used `=` emits `PushTop` first. Reads, `+=`, `||=`, and `&&=` restore the cache before the
  dereference. From 516.1668, the element is read with `ListGet` and dereferenced through
  `cache_key`, including nested elements (`*a?.l[1][2]`, `*a?.o.l[1][2]`, `*a?.g().l[1]`,
  `*a?.l[1][2] += 1`).
- **Call's field or `::` static in the last segment:** From 516.1668, the place is read, stored in
  `cache_key`, and dereferenced through `cache_key`, restoring the cache before the dereference (or
  after the write for `=`). Before 516.1668, a `::` static in that position first evaluates the
  expression before `::`.

DreamMaker refuses `(*a?.l[1])++` and `++`, `+=`, or `||=` through a dereferenced call's field or
list element before 516.1668, and refuses `*a?.o::sv = 1`, `*a?.g().v = 1`, `*a?.l[1] = 1`, and
`var/r = (*a?.l[1] = 2)` in 516.1668–516.1672.

Before 516.1673, DreamMaker omits the `null` tests of `a?.b ||= v` and `&&=`, while dmasm keeps
them. With `*`, DreamMaker on those builds also orders the cache restore differently (for example,
`SetVar cache_key` before `PopCache` for `*a?.g().v ||= 1` in 516.1668–516.1672) as part of the
same difference.

## `del` through a safe chain

`del` through a safe chain (`?.`, `?:`, or `?[]`) clears the place before `Del` by pushing `null`,
walking the chain again with `SetCachePopJmpIfNull` at each safe access, and writing `null` only if
every safe access found an object (`del a?.g()` and `del a?.type` write nothing). When the final
segment consists of plain fields, the write omits the `PushCache` and `PopCache` wrapper used by an
assignment or `++` through the same chain. A segment with a call, a `::` static, or a list element
still saves the cache around its write. `del` through a dereferenced safe chain (`del *a?.v`,
`del *a?.o?.v`, `del *a?.o.v`, `del *a?.l[1]`) clears the place the same way, writing `null` through
the dereference inside the skip. DreamMaker refuses `del *a?.l[1]` in 516.1668–516.1672. `del *a?.v++` is refused as unsupported
(see [statement details copied from DreamMaker](0026-statement-details-copied-from-dreammaker.md)).
Still different in bytecode: `del` through a dereferenced safe chain ending in a call's field, a
`::` static, or a call (`del *a?.g().v`, `del *a?.o::sv`, `del *a?.g()`, differing in cache-restore
order).

## `:=` through a safe chain

DreamMaker compiles `:=` through a safe chain (`?.`, `?:`, or `?[]`) without `null` tests and
evaluates the right-hand value before the receiver. For example, `a?.x := 1` emits `PushInt 1;
GetVar arg(0); SetVar cache; AssignInto cache["x"]`, so a `null` receiver raises a runtime error at
the `:=`.

After storing the receiver in the cache, DreamMaker saves the cache with `PushCache` before each
later step (another `?.` segment, a call, a list element, or a `::` static). A call step reached
from the step's object only through plain fields (`a?.g()`, `a?.o.g()`) restores its save right
before the call (`PushCache; PopCache; Call ...`) so the call runs on the right object. Every other
save, including a call step that follows a list element, a `::` static, or another call in its
segment (`a?.g().g().x`, `a?.l[1].g().x`, `a?.o::s.g().x`), is restored with `PopCache` only just
before `AssignInto`. Whenever a step changes the cache after one of those deferred saves, the
restores return the cache to the object it held at the earliest save not restored before a call, so
DreamMaker writes to that object instead of the target in the source. For most forms that is the
object before the first `?.` (`a?.o?.x := 1`, `a?.g().g().x := 1`, `a?.o::s.x := 1`, and
`a?.l[1].x := 7` write `a.x`, and `a?.l[1] := 5` writes `a[1]`, which raises a runtime error on a
datum), whereas a chain starting with a call that restored its save writes to a later object
(`a?.g()?.o?.x := 1` writes `a.g().x`). Chains with no cache-changing step after a deferred save
(such as `a?.x`, `a?.o.x`, `a?.g()?.x`, or `l?[1]`), or ending in a `::` static (`a?.o::s := 1`,
`a?.o?.o::s := 1`), write the intended target.

dmasm matches DreamMaker's no-`null`-test, value-first code wherever DreamMaker writes the intended
target. Deliberate difference: where DreamMaker restores the cache to an earlier object before
`AssignInto`, dmasm emits `AssignInto` before the `PopCache` instructions so it writes the target
in the source, and emits the BYOND bug warning `ByondSafeAssignIntoTarget`. When the target is a
non-static `::` variable after `?.` (`a?.o::v := 1`, `a?.o::s::v := 1`), DreamMaker also restores
the cache before `AssignInto` (writing `a.v` in `a?.o::v := 1`), while dmasm emits `AssignInto`
before `PopCache` (writing `a.o.v`) and warns with both `ByondSafeAssignIntoTarget` and
`ByondScopedVariableUpdate`. `a::o?.g()::y := 1` matches DreamMaker.

Deliberate limit (refused as unsupported, see
[refusing cursed DM code as unsupported](0037-cursed-code-is-unsupported.md)): dmasm refuses `:=`
through a dereferenced safe chain (`*a?.o := 1`, `*a?.o.x := 1`, `*a?.o?.x := 1`), where DreamMaker
emits no `null` test and (for `*a?.o?.x`) writes through `a`. It also refuses `:=` through `?.` into
a static reached through a `::` step (`a?.o::o::sv := 1`), where DreamMaker puts `PopCache` before
reading the `::` variable and so reads `initial(a.o)` where the source names `initial(a.o.o)`.

## `initial()` and `issaved()`

DreamMaker compiles the argument of `initial()` and `issaved()` without the `null` tests of its safe
accesses. The chain splits into segments at each `?.`:

- Each segment before the last enters with `SetVar cache; PushCache` and evaluates as an ordinary
  chain. Before the final read, the cache is restored once per saved segment back to the object
  before the first `?.`.
- In the last segment, a `::` static followed by more of the chain ends a saved segment
  (`initial(a?.o::s.x)` emits `PushCache; GetVar global("s"); SetVar cache; PopCache; GetVar
  initial(cache["x"])`). A `::` static at the very end, or a `::` on a non-static variable, starts
  the last segment instead (`initial(a?.o::n)`, `initial(a?.o::x)`, `initial(a?.o::type)`).
- Evaluating a segment starts from its last `::` static and skips everything before it
  (`initial(a?.o::s.o::s.x)` evaluates only `global("s")`).
- A static reached with `.` (`initial(a?.s.x)`, `initial(a?.s?.x)`) is read as `global("s")`.
- A `::` on a non-static variable in the last segment followed by more of the chain is read with
  `initial()` and stored in the cache (`initial(a?.o::o.x)` emits `GetVar initial(cache["o"]);
  SetVar cache; GetVar initial(cache["x"])`).

Because the cache is restored before the final read, a multi-segment chain ending in a field or a
non-static `::` variable (such as `initial(a?.o?.x)`, `initial(a?.o::s.x)`, or `initial(a?.o::x)`)
reads that variable from the object before the first `?.`. dmasm reproduces this behavior and emits
the BYOND bug warning `ByondSafeInitialReceiver` whenever the argument of `initial()` or `issaved()`
has more than one segment and ends in a field or a non-static `::` variable. No warning is emitted
when the argument ends in a `::` static or a static reached with `.`, whose default is the static's
own.

Limit: dmasm does not yet support `initial(a?.l[1])`, `initial(a?.g().x)`, `initial(a?[1])`, or the
same forms with `issaved()`. It refuses them even though DreamMaker compiles them.

## Applies to

- `dmasm/compiler/src/compiler/assignment.rs`: `emit_assignment`, `emit_value_assignment`
- `dmasm/compiler/src/compiler/builtin_procs.rs`: `initial_safe`, `safe_initial_place`, and the
  `initial()` and `issaved()` arms of `emit_code`
- `dmasm/compiler/src/compiler/follow.rs`: `emit_safe`, `emit_safe_inner`, `emit_from_cache`
- `dmasm/compiler/src/compiler/statements.rs`: `safe_chain` (the `deref` and `deref_change` fields
  of `SafeChain`), `emit_safe_chain_write`, `emit_safe_assign_into`, `SavedReceivers`,
  `emit_safe_logical_assign`, the `untyped` field of the safe write segments, `emit_safe_clear`,
  `emit_safe_deref_statement`, `emit_expr_statement`
- `dmasm/compiler/src/target.rs`: `derefs_safe_chain_before_restoring_cache`,
  `restores_cache_for_safe_element`
