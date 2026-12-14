# Looking up a key in an associative tree

auxtools does not locate BYOND's own tree search function, so `find_key` walks an associative
list's red-black tree (a `/list`'s associative part or an `/alist`'s tree) itself, reading memory
only and calling nothing in BYOND. It has to order keys exactly as BYOND does, or it misses keys
that are there.

BYOND orders keys by tag byte first, compared unsigned. Keys with the same tag compare as `f32` for
`ValueTag::Number` and by their unsigned payload dword for every other tag. Comparing numbers by
their raw dword instead would misorder negative numbers, whose sign bit is set, so the test's alist
mixes negative, fractional, and positive numbers with strings and a type path. `find_key` treats a
NaN key as equal to any number it meets; what BYOND does with a NaN key has not been checked.

The walk stops after 128 levels and returns null. A red-black tree of 2^32 nodes is at most 64
levels deep, so a sound tree never reaches the limit. It only stops a walk through a damaged tree
from looping forever.

Key order is tested only through `/alist` values, so only on BYOND 516: 516.1652, 516.1657,
516.1659, 516.1674, 516.1685, 516.1687, and 516.1689 on Windows, and those plus 516.1664 and
516.1670 on Linux. auxtools has no way to reach a plain `/list`'s tree, so that half is untested.
Every tag value BYOND uses is below `0x80`, so the test cannot tell an unsigned tag comparison from
a signed one.

## Applies to

- `auxtools/src/raw_types/lists.rs`: `find_key`, `compare`
- `tests/auxtest/src/lists.rs`: `find_keys`
- `tests/auxtest_host/auxtest_host.dm`: `auxtest_alist_tree`
