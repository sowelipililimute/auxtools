# Compiling `&&` and `||` chains and conditions around the test flag

BYOND keeps a test flag that comparisons and `Test` set and conditional jumps read, with some
instructions leaving their result only in the flag and others leaving a value that must be fetched
with `GetFlag` or checked with `Test`. DreamMaker picks between these forms from the source shape.

DreamMaker flattens `&&` and `||` chains through parentheses, so every operand of
`(a || b) || (c || d)` jumps straight to the end.

`==`, `in`, and `is*()` set the flag and return a flag result (`EvalKind::Flag`) that conditions
and `?:` branch on directly. A logic chain that folds down to a comparison still fetches the flag
with `GetFlag` and tests it with `Test`, and `is_logic` sees through parentheses to recognize such
chains.

For an expression statement whose result is only in the flag, dmasm deliberately drops
`GetFlag; Pop` in every form (bare, parenthesized, left over from a folded chain, or the chosen
branch of a constant ternary), whereas DreamMaker drops it only for the bare form. Because
`GetFlag; Pop` only pushes and discards the flag, behavior is unchanged. After `==` and
`cmptext()`, whose code ends in `Pop` before the flag is read, both compilers keep `GetFlag; Pop`
(`Teq; Pop; GetFlag; Pop` for `a == b`).

## Applies to

- `dmasm/compiler/src/compiler.rs`: `EvalKind::Flag`
- `dmasm/compiler/src/compiler/binary_ops.rs`: `&&` and `||` arm of `emit`, `flatten`
- `dmasm/compiler/src/compiler/fold.rs`: `is_logic`
- `dmasm/compiler/src/compiler/statements.rs`: `emit_condition`
- `dmasm/compiler/src/compiler/ternary.rs`: `emit`
