# Compiling weighted `pick()` into `PickSwitch` thresholds

When all weights are constant, DreamMaker compiles `pick(w1; a, w2; b, ...)` to a `PickSwitch` that
compares one random draw against cumulative thresholds. Those thresholds must match DreamMaker's
exactly, or the same random state picks a different entry.

A text weight counts as `0` (typically from writing `"a";5` in reverse). How DreamMaker handles
zero weights changed in BYOND build 516.1689:

- From 516.1689 onward (`keeps_zero_pick_weight`), a zero weight keeps its case at the previous
  threshold.
- Before 516.1689, DreamMaker omits the case for a numeric zero weight while keeping the entry's
  value code, whereas text weights always keep their case.
- Before 516.1689, when the last entry has a zero weight, DreamMaker's default jumps outside the
  proc. dmasm diverges deliberately by making the last entry whose weight is not a constant zero
  the default and warning with `ByondZeroWeightPick`.

## Applies to

- `dmasm/compiler/src/compiler/term.rs`: weighted `pick()` arm, `pick_weight`
- `dmasm/compiler/src/target.rs`: `keeps_zero_pick_weight`
