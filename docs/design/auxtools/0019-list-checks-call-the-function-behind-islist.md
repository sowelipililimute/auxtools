# List checks call the function behind `islist()`

A `filters` list and a single filter entry (`M.filters[1]`) share the same value tag, so the tag
cannot tell whether a value is a list. BYOND's exported list check also rejects a `filters` list on
`516.1659` (observed on Windows), so `List::is_list` calls BYOND's internal `value_is_list`
function, the function behind DM's `islist()`, located by signature rather than export.

`value_is_list`'s second argument controls whether a pointer to a list counts as a list. auxtools
passes `0`, matching the `islist()` opcode.

The 516 and later-515 signatures pin the highest list tag the function accepts (`0x54` on 515 and
`0x55` on 516, with Windows subtracting `0x0F` first and comparing against `0x45` or `0x46`). If a
later BYOND build adds a list tag, that bound changes and those signatures must be updated.

## Applies to

- `auxtools/src/list.rs`: `List::is_list`
- `auxtools/src/raw_types/funcs.cpp`: `value_is_list`
- `auxtools/src/registry/linux.rs`: `value_is_list` recipes
- `auxtools/src/registry/windows.rs`: `value_is_list` recipes
