# Integer and bit conversions during constant folding

DM numbers are 32-bit floats. Integer and bit operations convert them first, and BYOND's
conversions follow x86 instructions rather than Rust's `as` semantics, so the compiler reproduces
each conversion explicitly to fold the same values as DreamMaker.

- **Integer conversion (`int`):** Truncates the value, turning `NaN` or any out-of-range number into
  `i32::MIN` (x86 semantics). Rust's `as` saturates instead, so `int` checks the range itself.
- **Bit operations (`bits`):** Work on 24 bits. A number outside the `i32` range becomes the nearest
  `i32` and then its low 24 bits, which `bits` relies on `as i32` saturation to produce.
- **Bitwise NOT (`~x`, `not_bits`):** Takes `x` as a `u32`, unlike other bit operations. Negative
  numbers and `NaN` become `0`, numbers above `2**32` become `0xFFFFFFFF`, and the rest wrap,
  producing the low 24 bits of the complement.
- **Shifts:** Use the low five bits of the count (x86) after capping the count at `65535`, and a
  negative count shifts nothing. A negative number shifted left gives `0`, while shifted right its
  24 bits shift, and a left shift's result is cut to 24 bits.
- **Modulo (`mod_int`):** Converts each operand to `i32` with saturation to `2147483647` and
  `-2147483647`, except exactly `2**31` and `NaN`, which become `i32::MIN`.

For a bit-operation constant outside the 32-bit range, DreamMaker produces erratic, build-dependent
bits. dmasm does not reproduce them and warns with `BitOperandOutOfRange`.

When only the left operand of `&`, `|`, or `^` is constant, DreamMaker stores it as its low 24 bits.
A constant right operand, and a shift's constant operand, are stored as written. In debugger
expressions, a left operand outside the `i32` range is stored as written.

## Applies to

- `dmasm/compiler/src/compiler/fold.rs`: `int`, `bits`, `not_bits`, `wide`, `warn_bits`, `mod_int`,
  `numbers`
- `dmasm/compiler/src/compiler/binary_ops.rs`: bit operator arm of `emit`
