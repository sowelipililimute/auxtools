# Interleaved `.dme` locations in the last proc's line records

When a `.dme` file has a `#define` after its last `#include`, DreamMaker starts the last proc of the
last included file with the `.dme`'s location between two records of the proc's line. For the effect
and how the debug server handles it, see
[how `DbgFile` and `DbgLine` are read and kept](../debug-server/0006-how-dbgfile-and-dbgline-are-read-and-kept.md).

`hot_reload_test_host.dme` and `attach_host.dme` reproduce this on purpose by keeping
`#define AFTER_THE_CODE` after their includes, with `last_in_file` kept as the last proc of
`resources.dm` and `attach_host.dm`. Both `hot_reload_test` and `launcher_test` check that the
`.dme`'s location appears in `last_in_file`'s records, so removing the define or adding a proc after
`last_in_file` makes those checks fail with a message about the `.dme`'s place. `hot_reload_test`
also checks that a breakpoint moved onto that line by a reload lands after both records, where a new
breakpoint lands, because both use `Code::offset_of`, which skips the inserted `.dme` records.

## Applies to

- `debug_server/src/code_index.rs`: `Code::offset_of`
- `tests/hot_reload_test_host/hot_reload_test_host.dme`
- `tests/hot_reload_test_host/resources.dm`: `last_in_file`
- `tests/launcher_test_host/attach_host.dme`
- `tests/launcher_test_host/attach_host.dm`: `last_in_file`
- `tests/hot_reload_test/src/main.rs`: `/last_in_file` breakpoint check
- `tests/launcher_test/src/inspect.rs`: `.dme` marker check after `disassemble /proc/last_in_file`
