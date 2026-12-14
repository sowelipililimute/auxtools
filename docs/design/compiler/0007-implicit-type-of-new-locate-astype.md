# Implicit types for `new`, `locate()`, and `astype()`

A bare `new`, a `locate()` with no type, and a one-argument `astype(x)` take the type of the
variable they are assigned to, and DreamMaker rejects them when it finds no type. dmasm replicates
DreamMaker's typing rules, except that debugger expressions do not reject an untyped destination:

- DreamMaker applies the destination's type to every such term anywhere in the assignment's value,
  including nested operands and arguments. A nested assignment supplies its own destination's type.
- For a list-element assignment, the type is the holder's declared type. A list declared `/list`
  gives `/list`, and `args` counts as `/list`.
- DreamMaker types a variable read through a proc's return value, but not the return value itself,
  so `astype(make())` is an error.
- A call after the place's last safe access leaves the place untyped: `make().child = new` is an
  error, whereas `make()?.child = new` creates `child`'s declared type.
- Before BYOND build 516.1673, DreamMaker rejects these terms as the value of `||=` or `&&=`
  through `?.`, and from 516.1673 onward it types them as usual.
- Two-argument `istype(x, y)` and `astype(x, y)` set the implicit type for `y` to `x`'s declared
  type (or mark it untyped when `x` has no static type), overriding any enclosing assignment. This
  covers `__IMPLIED_TYPE__`, `new`, `new __IMPLIED_TYPE__`, and `locate()` inside the second
  argument.
- Deliberate limit: DreamMaker builds `new __IMPLIED_TYPE__.field` as `(new __IMPLIED_TYPE__).field`,
  whereas the parser reads `new __IMPLIED_TYPE__.field` as a `NewMiniExpr` with fields. dmasm
  refuses field accesses on `__IMPLIED_TYPE__` inside `new` rather than looking up a global named
  `__IMPLIED_TYPE__`.

## Applies to

- `dmasm/compiler/src/compiler.rs`: `implicit_type` field, `assignment_destination`,
  `destination_type`, `place_type_name`, `implied_type`
- `dmasm/compiler/src/compiler/builtin_procs.rs`: `emit_code` (`istype` and `astype` arms)
- `dmasm/compiler/src/compiler/term.rs`: `Term::NewMiniExpr` (`__IMPLIED_TYPE__` arm)
- `dmasm/compiler/src/compiler/procs.rs`: `expr_type`, `place_typed`
- `dmasm/compiler/src/target.rs`: `types_safe_logical_assignment`
