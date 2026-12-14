# Statement compilation details matched to DreamMaker

Several DM statements compile in ways the source syntax does not suggest. dmasm matches DreamMaker
on these details, except for the deliberate divergences and deliberate limits noted below.

- **Local declarations:** Locals without a value are initialized to `null` only after the first
  `for` loop with a head, label, `switch`, or `pick()` in the proc. A `for ()` with no head does
  not count. DreamMaker refuses any local declaration whose name is already visible at that point
  (a visible local, proc static, or parameter) with "duplicate definition", including in nested
  blocks, `var/static` and `var/const`, repeated names in one statement (`var/a = 1, a = 2`),
  `catch(var/...)`, and variables declared in `for` heads (`for (var/i = ...)`, `for (var/i in L)`,
  `for (var/i in A to B)`, and both names of `for (var/k, v in L)`). Reusing a name after the
  earlier declaration's block has ended (such as after an `if` or `for`, or in separate `if` and
  `else` branches or `switch` cases) is allowed. DreamMaker also refuses locals named `src`, `usr`,
  `args`, `world`, or `null` (and, from BYOND 516, `caller` or `callee`) with "conflicts with
  built-in variable", unless declared with `var/static` or `var/global`. dmasm enforces the same
  rules (`Id::DuplicateDefinition`).
- **Local declarations with list sizes:** `var/L[n]` evaluates `n` and creates the list with
  `EmptyList`. With two or more sizes (`var/L[2][3]`), DreamMaker compiles `new /list(2, 3)` instead
  (`PushVal /list`, the sizes, `New`). An empty size is skipped, so `var/L[][3]` compiles like
  `var/L[3]`. Inside a loop, and wherever locals without a value are initialized to `null` (under
  the **Local declarations** rule above), the variable is set to `null` first and then to the new
  list. The parser provides these sizes as `Term::SizedList`, which dmasm compiles directly. With
  both list sizes and an initializer (`var/L[f()] = list(1)`), DreamMaker assigns the initializer,
  then evaluates the sizes (provided by the parser in `VarStatement::list_sizes`) and builds the
  list (`EmptyList`, or `New` for two or more sizes), leaving it on the stack. Inside a range loop,
  whose counters live on the stack, that leftover list ends the loop after its first iteration (for
  example, `for (var/i in 1 to 3)` around it runs once). dmasm emits the same code and warns
  `ByondSizedListLeftOnStack` inside a range loop.
- **Assignment operator overloads:** An assignment operator overload (such as `operator+=`) begins
  with `. = src` at the header's line, so an overload that returns nothing leaves the variable
  unchanged.
- **`del`:** `del` writes `null` to its target place before `Del` (so `Del()` sees the place
  cleared), and deleting `src` ends the proc. When the chain before the final field includes calls
  or non-safe list elements (such as `del a.g().d`, `del a.l[1].d`, or `del a::s.g().d`), DreamMaker
  clears the place by evaluating the entire chain a second time, running those calls and list
  lookups again. It also clears through pointers (`del *p`, `del *a.v`, `del *a.o.v`, `del *a::sv`,
  and `del *a.g().d`, dereferencing computed places through `cache_key` from 516.1668). DreamMaker
  refuses `del *a::sv` and `del *a.g().d` in 516.1668–516.1672. From 516.1668, `del` through a
  dereferenced list element (`del *l[1]`, `del *a.l[1]`, `del *args[1]`, `del *a.vars["v"]`,
  `del *a.l[i++]`, `del *a.l[1][2]`, `del *a.g().l[1]`) still differs in bytecode because DreamMaker
  uses `*cache[cache_key]`. For `del` through a safe chain (including a dereferenced safe chain),
  see [cache use and typing in `?.` and `?:` chains](0003-safe-navigation-chains.md). Deliberate
  limits (refused as unsupported, see
  [refusing cursed DM code as unsupported](0037-cursed-code-is-unsupported.md)): dmasm refuses `del`
  through a pointer that it does not clear before `Del`, where DreamMaker writes `null` through the
  pointer before deleting (such as `del *(a?.v)`, `del *a?.v++`, `del *++a?.v`, `del *a?.l[1]++`,
  and from 516.1668 `del *(f())`, `del *(a.g())`, `del *(p + 1)`, and `del *(p || i)`). This
  includes pointers whose operand has operators or parentheses (`del *(p)`, `del *p++`,
  `del *a.v++`, `del *(p++)`, `del *++p`, `del *-p`, `del *&x`, and `del *(&a.v)`), where DreamMaker
  clears differently before and from 516.1668: it strips the operators before 516.1668 (except `&`,
  see [compiling `&` and `*` pointers](0028-pointers.md)) and evaluates the operand again from
  516.1668. dmasm also refuses `del` of a `:` or `?:` field whose name is a built-in `const` on some
  type and is declared writable only in code (no built-in type declares it writable), such as
  `del c:realtime` with `/datum/q/var/realtime`, because DreamMaker does not write `null` back there
  while dmasm's constant checks would.
- **Folded `if` chains:** When an `if` chain folds, a false arm after the last live arm still emits
  its jump to the end, as if an `else` were present.
- **`switch`:** `switch` lists each arm's values last to first and stores a case of `-0` as `0`.
- **`in` after an assignment:** `x = a in L` parses as `(x = a) in L`, and DreamMaker ignores the
  `in` result.
- **Assignments used as values:** For a plain `=` whose value is used (`return x.y = 1`),
  DreamMaker emits `PushTop` before the target and `SetVar` after it when the target is computed
  (its object is a stack value moved into the cache, or it is a pointer dereference), decided by
  whether emitting the target stored into the cache (`cached_values`) or gave a pointer dereference.
  A list element uses `PushTop` and `ListSet`, and any other target uses `SetVarExpr`.
- **Call statements:** An expression statement that is a proc call compiles to `CallStatement`. It
  stays `Call` in both compilers when parenthesized (`(a.g())`) or when the receiver is saved with
  `PushCache` and `PopCache` around the arguments (`l[1].g()`). Deliberate difference: dmasm also
  emits `CallStatement` for the call left by a folded `&&` or `||` chain or the chosen branch of a
  constant ternary (also inside parentheses), where DreamMaker emits `Call`, so that opcode differs.
- **Parameter defaults:** DreamMaker reads a parameter default that is a variable, or a `.` field
  chain of one, divided by a number without spaces (`a/2`, `a.b/10`) as a path, dropping the
  division. Deliberate divergence: dmasm performs the division and warns
  `ByondDefaultDivisionDropped` for any default of that shape, because the parsed tree does not
  record the spacing.
- **`input()` with two `in` lists:** `input("x") in L in M` parses as `input("x") in (L in M)`,
  while DreamMaker 516.1689 compiles `(input("x") in L) in M`. Deliberate limit: dmasm refuses it as
  unsupported. A parenthesized list (`input("x") in (L in M)`) compiles. (`locate()` already stops
  its list before a second `in`.)

## `catch` parameters

DreamMaker refuses a `catch` with more than one parameter ("bad catch") and ignores a `;` before
the closing `)` (`catch(e;)` and parameterless `catch(;)`).

dmasm compiles parameters that DreamMaker stores into directly: a variable, a global or static
(`::x`, `global.x`), `.`, `src`, `usr`, `world`, a chain of `.` or `:` fields from a variable, `*`
on those (from BYOND build 516.1668, also on a field chain), and a `var/` declaration, also inside
parentheses (`catch((var/e))`) or under `*`. A trailing separator after a field chain is ignored
(`catch(a.n.)`).

A `var/` declaration is declared in the block enclosing the `try`, so it remains visible after the
`catch` block. `catch(var/static/s)` and `catch(var/global/s)` are proc statics numbered in source
order with the proc's other statics. DreamMaker refuses `const` anywhere in the path ("cannot change
constant value"), and its duplicate-name check follows the local-declaration rule above.

Deliberate limits (refused as unsupported, see
[refusing cursed DM code as unsupported](0037-cursed-code-is-unsupported.md)):

- Parameters that DreamMaker strips to a store without evaluating: unary operators other than `*`,
  assignments (dropping the right-hand side, as in `catch(var/e = f())`), and calls to built-in
  procs (`list(a)`, `length(a)`), including a `var/` nested inside them (`catch(-(var/e))`).
  DreamMaker stores the exception and skips the rest.
- Parameters that need evaluation, such as a list element (`catch(L[1])`), a call (`catch(a.f().n)`),
  a parenthesized term with fields, `::gt.n`, safe access (`catch(a?.n)`), `null`, `..()`, list
  sizes (`catch(var/list/e[3])`), `catch(var/e.)`, and `catch(a..)`. DreamMaker stores through
  whatever the cache and `cache_key` last held: at run time a list item typically fails with "bad
  index", `catch(::gt.n)` writes into another object's `n`, and `catch(null)` fails with "writing to
  read-only variable".

Other forms DreamMaker refuses (literals, binary operators, and user proc calls) are refused with
"expected an assignable expression".

Deliberate limit: dmasm refuses `catch(global)`, `catch(list(global))`, and `catch(var/global)`.
For these, DreamMaker writes a `SetVar` whose operand is the next instruction's opcode, so the rest
of the proc runs misaligned.

## Applies to

- `dmasm/compiler/src/compiler.rs`: `Compiler::emit_place`, `cached_values` field
- `dmasm/compiler/src/compiler/assignment.rs`: `emit_value_assignment`
- `dmasm/compiler/src/compiler/follow.rs`: the method call arms of the chain
- `dmasm/compiler/src/compiler/procs.rs`: `clear_new_vars` in `ProcCtx` (set in
  `Compiler::emit_ins` and `emit_statement`), `is_builtin_const_unless_in_code`
- `dmasm/compiler/src/syntax.rs`: `catch_declarations`, `catch_stored_name`
- `dmasm/compiler/src/compiler/statements.rs`: overload start, `refuse_visible_name`, folded `If`,
  `Switch`, `ForList`, `ForRange`, `ForKeyValue`, `TryCatch`, and `Del` arms, `emit_var_statement`,
  `is_deletable_place`, `constant_value`, `in` case and fallback arm of `emit_expr_statement_inner`,
  `path_division`, `emit_catch_store`, `place_var_unevaluated`
- `dmasm/compiler/src/compiler/term.rs`: the `SizedList` term, the `Input` term
- `dmasm/reload/src/reload/global_init.rs`: `static_statements`
- `dmasm/reload/src/reload/locals.rs`: `declared`
