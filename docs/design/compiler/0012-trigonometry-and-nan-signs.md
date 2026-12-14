# Folding trigonometry and NaN signs with BYOND's algorithms

BYOND computes trigonometry in degrees with its own argument reduction, and BYOND 515 and 516
reduce angles differently. Invalid operations on x86 produce the default NaN with the sign bit set
(`DEFAULT_NAN`), which BYOND carries through and some functions flip, whereas Rust's NaN is
positive and host math libraries treat NaN signs differently. Following the target build, the
compiler folds these functions with its own algorithms and `DEFAULT_NAN`, because even a single-bit
difference or a flipped NaN sign changes the bytecode and can change program output.

- **`abs()` and inverse functions:** `abs()` preserves a NaN's sign, so the compiler negates only
  values below zero (Rust's `f64::abs` clears the sign). `arcsin()`, `arccos()`, and `arctan()`
  leave a NaN unchanged, except BYOND 515's `arccos()`, which clears its sign. The compiler never
  passes a NaN to the host's inverse trigonometric functions because a 32-bit build's functions
  give a different sign.
- **`sin()` and `cos()`:** BYOND 515 converts the angle to radians directly, and an infinite angle
  gives the negative NaN. BYOND 516 reduces finite angles into `[0, 360)` by quadrants so axis
  values are exact (`cos(90)` is `-0`). In BYOND 516, an infinite angle gives the negative NaN, the
  sign of an infinite or NaN angle is kept aside and restored on `sin()`'s result (so
  `sin(-1.#INF)` is a positive NaN), and `cos()` clears a NaN's sign.
- **`tan()`:** BYOND 515 converts to radians directly. BYOND 516 reduces the angle into
  `(-180, 180]`, strips its sign, reduces to at most 45 degrees, computes in `f64`, and rounds to
  `f32` before taking the reciprocal and restoring the sign. That order makes `tan(90)` equal
  `-inf`, `tan(270)` equal `inf`, and `tan(60)` equal the `f32` reciprocal of `tan(30)`. An
  infinite angle gives the negative NaN, and in BYOND 516 the angle's sign is restored on it (so
  `tan(-1.#INF)` is a positive NaN). A NaN input stays NaN.
- **`arctan(x, y)` and platform precision:** A `y` of `-0` counts as `0`, so `arctan(-1, -0)` is
  `180`, not `-180`. Inverse trigonometric functions also depend on the platform DreamMaker ran on,
  as described in
  [inverse trigonometry folding and glibc rounding](0013-inverse-trig-depends-on-glibc.md).

## Applies to

- `dmasm/compiler/src/compiler/versions.rs`: `DEFAULT_NAN`, `sin_cos`, `tan`
- `dmasm/compiler/src/compiler/fold.rs`: `math1`, `arctan2_radians`
