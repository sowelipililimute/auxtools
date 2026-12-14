# Tracking the cache register as DreamMaker does

BYOND reads a field chain such as `a.b.c` through a cache register, and DreamMaker omits a load
when it knows the cache already holds the chain's base. dmasm must reuse the cache in the exact
same places. Reusing it where DreamMaker reloads can read a different object if the chain changed
in between, while reloading where DreamMaker reuses only makes the bytecode differ.

## Labels and the ternary exception

- DreamMaker knows the cache at a label only when exactly one jump targets it and the preceding
  code does not fall through, carrying the cache state at that jump (several jumps with different
  states leave the cache unknown). Only `Jmp`, `JmpLoop`, `Switch`, `SwitchRange`, `PickSwitch`,
  and `PickProb` end fall-through for DreamMaker. A label after `Ret` or `End` counts as fallen
  through to, so DreamMaker forgets the cache there. Do not add `Ret` or `End` to the compiler's
  list.
- A jump from `Spawn` carries no knowledge, leaving the cache unknown after a spawned block.
- In a ternary, the right-hand branch has one incoming jump and no fall-through, yet DreamMaker
  forgets the cache there. The ternary compiler clears it explicitly because keeping it, though
  valid, would make the bytecode differ. The comparison tool omits this exception and need not,
  since DreamMaker reloads the chain on the right-hand side and leaves no omitted load to expand.

## Statements, folded logic, and calls

- DreamMaker forgets the cache at the start of every `for` loop (every form) and at the end of
  every loop, including `while` and `do ... while`. A `for (x in L)` loop reads the list again
  rather than reusing the cache from before the loop.
- When every arm of an `if` chain folds away, DreamMaker still forgets the cache, both where no arm
  is left and after the arm it keeps.
- At the end of an assignment statement (`x = y`, `x += y`, `x++`, even when `x` is a local
  variable), DreamMaker forgets a cached field chain of more than one step. Assignments to a list
  element and variable declarations do not do this.
- An explicit `src.a.b` and a bare `a.b` do not share the cache, so neither reuses what the other
  loaded.
- Wherever DreamMaker folds `&&` or `||`, including dropping an operand because a constant decides
  the chain, it forgets the cache regardless of the folded result's type (number, text, `null`, or
  path).
- Calls not made through the cache, along with `Del`, `Sleep`, increments and decrements, and
  `PushEval` (the set in `track_cache`), make DreamMaker forget a cached field chain of more than
  one step, but not a single-step cache. `a.b.f()` keeps the old receiver cached even if `f`
  changes the chain, matching DreamMaker.
- A computed receiver (a stack value or a list element) is placed in the cache and saved with
  `PushCache` and `PopCache` across the arguments, because the arguments may change the cache. A
  variable-chain receiver goes into the call operand after the arguments instead.

## Applies to

- `dmasm/compiler/src/compiler.rs`: `Compiler::emit_ins`, `emit_label`, `emit_loop_label`,
  `end_assignment_statement`, and the folded-logic check in `Compiler::emit_inner_expr`
- `dmasm/compiler/src/compiler/ternary.rs`: `emit_branches_after_test`
- `dmasm/compiler/src/compiler/binary_ops.rs`: the `&&` and `||` chain in `emit`
- `dmasm/compiler/src/compiler/statements.rs`: `emit_statement`, the folded `if`, and the `ForList`
  arm
- `dmasm/compiler/src/compiler/procs.rs`: `track_cache`
- `dmasm/compiler/src/compiler/follow.rs`: the method call arms of the chain
- `dmasm/compiler/examples/compare_dreammaker/compare.rs`: `normalize`, `compare`
