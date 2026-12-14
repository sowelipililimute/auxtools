# BYOND calling conventions and single-byte `Value` tag masking

BYOND is 32-bit x86. The internal functions that auxtools calls are `cdecl` on Windows, while on
Linux some take their first arguments in registers (GCC `regparm`) and some are `cdecl`.

Nothing in the binary names a function's convention, so it is read from the function's first
instructions. Reading `EAX` or `EDX` before touching stack arguments means register arguments
(`LINUX_REGPARM2` or `LINUX_REGPARM3`), reading `[esp+arg_N]` means `cdecl`, and a function
returning a `Value` takes the return buffer's address in `EAX`.

Two conventions change across Linux builds:

- `remove_from_list` takes its arguments in registers up to `516.1673` and on the stack from
  `516.1674` (`LINUX_REMOVE_FROM_LIST_ON_STACK`).
- `get_length` returns a count in `EAX` before `515.1644` and a `Value` through a buffer from
  `515.1644` (`LINUX_FRAMELESS`).

BYOND leaves the upper three bytes of a returned `Value`'s tag word undefined (seen on Linux
`get_length`). Any tag comparison therefore masks the tag to one byte first, and every wrapper
except `call_proc_by_id` and `read_pointer` masks a `Value`'s tag with `clean` before passing it to
BYOND. The `u8` and `u32` comparisons with `ValueTag` under the `internals` feature compare the
whole integer, so a tag read from a dword BYOND returned still has to be masked to one byte first.

## Applies to

- `auxtools/src/hooks.h`: `LINUX_REGPARM2`, `LINUX_REGPARM3`, `clean`
- `auxtools/src/raw_types/funcs.h`: `DECLARE_byond_REGPARM2`, `DECLARE_byond_REGPARM3`
- `auxtools/src/raw_types/funcs.cpp`: `remove_from_list`, `get_length`, `length_value_to_count`
- `auxtools/src/raw_types/values.rs`: `tag_eq_int`
- `auxtools/src/symbols.rs`: `remove_from_list_in_registers`, `get_length_returns_count`
- `auxtools/src/registry/builds.rs`: `LINUX_FRAMELESS`, `LINUX_REMOVE_FROM_LIST_ON_STACK`
