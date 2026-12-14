# Copying BYOND's shared scratch list after `range()` and `orange()`

`Range`, `ORange`, and the Target forms of `View`, `OView`, and `Block` fill and push one shared
scratch list that the next call of that kind overwrites. DreamMaker follows `range()` and
`orange()` with `CopyList` except on the left of `<<`, and emits the Target forms only on the left
of `<<`, without copying.

dmasm deliberately always follows `range()` and `orange()` with `CopyList` (including on the left
of `<<`) and never emits the Target forms. Omitting the copy would let a later `range()` overwrite
a list code still holds, while the extra copy costs only time, though the bytecode there differs.
The bytecode crate keeps the Target forms only to read and write DreamMaker's output.

## Applies to

- `dmasm/compiler/src/compiler/builtin_procs.rs`: `range` and `orange` case in `emit`
- `dmasm/bytecode/src/instructions.rs`: `View`, `ViewTarget`, `OViewTarget`, `BlockTarget`,
  `Range`, `ORange`
