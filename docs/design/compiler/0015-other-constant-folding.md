# Matching DreamMaker's constant folding and edge cases

To match DreamMaker's bytecode, dmasm reproduces DreamMaker's expression regrouping, hash and text
folding, and edge-case folding rules where compile-time results differ from run time.

- **Regrouping:** DreamMaker regroups chains of `+`, `*`, `&`, `|`, and `^` recursively, turning
  `a + (b + c) + d` into `a + ((b + c) + d)`. Because regrouping decides which constants sit
  adjacent and fold together, dmasm does the same so `a + 1 + 2` and `a + (1 + 2)` match
  DreamMaker's folding.
- **Hashes and text:** The `md-5` and `sha1` dependencies exist only to fold constant `md5()` and
  `sha1()` calls into hash strings to match DreamMaker, and removing them would make that bytecode
  differ. `text2ascii()` and `text2ascii_char()` on constant text fold to the code of the whole
  first character rather than its first byte (empty text gives `0`).
- **Shifts with text or `null`:** Shifting text or `null`, or shifting by text or `null`, folds as
  if the text or `null` were `0`. A shift of text or `null` gives `0`, and a number shifted by text
  or `null` gives its 24 bits unshifted.
- **Division by text or `null`:** A number divided by text or by `null` folds to the number itself
  on every target build, even though BYOND 516 treats division by `null` as division by zero at run
  time.
- **Powers of zero:** `0` raised to a negative or NaN power folds to `0`, except `0 ** -1`, which
  folds to infinity.

## Applies to

- `dmasm/compiler/src/compiler/binary_ops.rs`: `regroup`
- `dmasm/compiler/src/compiler/fold.rs`: `constant`, `numbers`
- `dmasm/compiler/Cargo.toml`: `md-5` and `sha1` dependencies
