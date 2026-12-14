# A deleted `src` becomes tag `0x22`

When a datum is hard-deleted (`del`), BYOND writes `ValueTag::ErasedDatum` (`0x22`) with a zero
payload over the `src` of every frame whose `src` is that datum. Every other reference to it in a
frame (arguments, locals, `usr`, `.`, and the operand stack) becomes plain null.

A frame whose `src` is erased stops at its next check (for example, when a call it made returns)
and gives its caller its current `.`. So the test reads `0x22` from a frame's `src`, not from a
local or argument: `auxtest_erase` deletes the `src` of its caller `outer`, then calls the hooked
`auxtest_erased_check`, which walks up the frames to the one running `outer`. It finds that frame
by proc ID rather than taking the parent frame, because on Linux builds before 516.1664 a hooked
proc already has a frame of its own when the hook runs (see
[hooks run from the instruction hook](../auxtools/0005-hooks-run-from-the-instruction-hook-where-proc-calls-bypass-the-detour.md)).
The verdict goes through a static that `auxtest_erased_verdict` returns, because `outer` is cut
short once its `src` is erased.

Tested on 515.1637, 515.1644, 515.1647, 516.1652, 516.1657, 516.1659, 516.1674, 516.1685,
516.1687, and 516.1689 on Windows, and those plus 516.1664 and 516.1670 on Linux.

## Applies to

- `tests/auxtest/src/erased.rs`: `erased_check`, `auxtest_erased_verdict`
- `tests/auxtest_host/auxtest_host.dm`: `outer`, `auxtest_erase`
- `auxtools/src/raw_types/values.rs`: `ErasedDatum`
