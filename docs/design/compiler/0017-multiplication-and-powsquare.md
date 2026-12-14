# Emitting `PowSquare` for `x ** 2` and `x * x`

DreamMaker emits `PowSquare` for `x ** 2` and for a multiplication whose operands are the same
plain variable (`x * x`). Because `PowSquare` and `Mul` give the same value and a plain variable
has no side effects, these rules only affect bytecode parity.

- A fraction never counts as a plain variable because DreamMaker does not treat two equal fractions
  as the same operand.
- When a multiplication is the left operand of another multiplication, DreamMaker emits no
  `PowSquare` for the inner one, whether parenthesized or not: `x * x * y` and `(x * x) * y` do not
  square `x`, whereas `f(x * x) * y` and `-(x * x) * y` do.

## Applies to

- `dmasm/compiler/src/compiler/binary_ops.rs`: `Pow` and `Mul` arms of `emit`, `same_variable`,
  `is_plain_variable`
- `dmasm/compiler/src/compiler.rs`: `mul_lhs` field of `Compiler`
