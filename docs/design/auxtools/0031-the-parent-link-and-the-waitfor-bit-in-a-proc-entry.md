# The parent link and the waitfor bit in a proc entry

`ProcMetadata::next_override` (offset 40 of `ProcEntry`) holds the override link BYOND's `..()`
handler usually follows, and bit `0x04` of `ProcEntry::flags` is the proc's `set waitfor`.
`ProcInternals::parent` and the public `flags` field read them.

At world startup, before `world/New()`, BYOND links each definition of a proc name through
`next_override` to the next definition toward the base, most derived first, with `0xFFFF` ending
the chain. `ProcInternals::parent` returns `None` for `0xFFFF`, which means no DM definition is
linked there, not that `..()` calls nothing:

- On `0xFFFF`, BYOND's `..()` handler calls a built-in by the proc's name, which is how `..()`
  works in `/mob/New` or `/client/Login`.
- On Windows 516.1687, an override of a verb reads `0xFFFF` while a parent verb exists, and the
  interpreter's `..()` still runs that parent verb.

Bit `0x04` of `flags` is set on a plain proc and clear on a proc with `set waitfor = 0`. Bit
`0x100` is `set background`. The rest of the word is not mapped.

The chain for proc overrides on a type and its subtypes, and the `0x04` bit, are tested on
515.1637, 515.1644, 515.1647, 516.1652, 516.1657, 516.1659, 516.1674, 516.1685, 516.1687, and
516.1689 on Windows, and those plus 516.1664 and 516.1670 on Linux.

## Applies to

- `auxtools/src/internals.rs`: `ProcInternals::parent`
- `auxtools/src/raw_types/procs.rs`: `ProcEntry`, `ProcMetadata`
- `tests/auxtest/src/procs.rs`: `test_proc_internals`
- `tests/auxtest_host/auxtest_host.dm`: `auxtest_does_not_wait`
