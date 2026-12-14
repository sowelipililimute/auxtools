# Type record fields written by a reload

When a reload sets built-in variable defaults or adds a type, it writes directly to BYOND's type
record, built-in value list, and mob table.

## Record, value list, and mob table layout

- A movable type's record keeps bound and step values at `0x40` to `0x54`. At `0x40`, the low 16
  bits hold `bound_x` and the high 16 hold `bound_y` (both can be negative). At `0x44`, the low 16
  hold `bound_width` and the high 16 hold `bound_height`. Offsets `0x48`, `0x4C`, and `0x50` hold
  `step_x`, `step_y`, and `step_size` as 32-bit floats.
- `mouse_opacity` is two bits of the type flags (`0x3000`) holding the value minus one, so the
  default `1` is stored as `0`.
- A built-in value list holds entries of a name string ID followed by a value encoded as for
  `PushVal`. A number (tag `0x2A`) is its tag word then the two 16-bit halves of its bits, high half
  first (four words with the name). Any other value puts bits 16 to 23 of its data in the tag word's
  second byte then the low 16 bits (three words with the name). A string has tag `0x06`.
- Only mob types have an entry in BYOND's mob table, holding the key text, `sight`, `see_in_dark`,
  and `see_invisible`.

## Reload writes, defaults, and inheritance

Bound, step, and other list-held built-ins are written as value list entries, replacing an entry of
the same name. A bound or step default written by a reload, on an existing type or as a new type's
own default, goes only to the value list entry and not the `0x40` block. Whether BYOND then reads
the stale block is unverified.

A new type starts as a copy of its parent's whole entry (see
[adding and editing types in BYOND's type table](../auxtools/0015-how-auxtools-adds-and-edits-types-in-byonds-type-table.md)).
In BYOND, a type with no `name` of its own or from an ancestor is named after the last segment of
its path, and its `text` is the first letter of its name. When neither the type nor an ancestor sets
`name`, the reload gives the record the last path segment with underscores turned into spaces. When
neither sets `text` and the type has a `name` of its own (from source or derived), it gets that
name's first letter.

A type that inherits built-ins again (a retried unsettled type or a reparented type) copies them
variable by variable (`RECORD_BUILTINS`). Inheriting all built-ins walks the mob-only variables for
every type, skipping them when the parent has no mob entry instead of failing. Re-inheriting a bound
or step variable copies both the list entry and the matching part of the `0x40` block. A parent
change rebuilds the block from the new parent's block and the type's own values, applying `bounds`
and individual bound or step entries in list order.

In BYOND, `bounds` accepts a number (truncated and clamped to `1..=32767` for both width and
height), a single `"W,H"` pair (treated as `"1,1 to W,H"`), or a `"x1,y1 to x2,y2"` range with
case-insensitive `"to "` (requiring an ASCII space after `to`), optional parentheses around either
point, per-axis min/max ordering, 16-bit wrapping, and zero width or height clamped to `1`. BYOND
parses `bounds` text through its `screen_loc` parser and discards any `:offset` suffixes (parsed
with base-zero integer rules: decimal, `0...` octal, or `0x`/`0X` hex) rather than scaling them by
`world.icon_size`. Because the `screen_loc` parser marks unset coordinates with `-1053` (`0xfbe3`),
a first coordinate that truncates or wraps to `-1053` leaves X unset so the second coordinate
overwrites X while Y stays `-1053`. Invalid text (including `"WxH"`) and non-string, non-numeric
values such as `null` reset the four bound fields to `(0, 0, width, height)` from the running
world's `world.icon_size` (a number for square tiles, or `"WxH"` text for non-square tiles). Exotic
`screen_loc` expressions (direction keywords and their prefixes such as `N` or `NO`, `%`, inline
`+`/`-` arithmetic, hex coordinates, and empty comma sides) are a deliberate limit: `bounds_block`
warns and leaves the new parent's bounds in the cached `0x40` block (the type's own `bounds` entry
stays in the built-in value list, which BYOND evaluates for new instances and `initial()`).

## Applies to

- `debug_server/src/hot_reload.rs`: `builtin_writes`, `write_builtins`, `add_type`
- `debug_server/src/reload_inherit.rs`: `bounds_place`, `listed_entries`, `copy_builtin`
- `debug_server/src/reload_reparent.rs`: `RECORD_BUILTINS`, `inherit_builtins`, `inherit_all_builtins`, `bounds_block`, `parse_bounds`, `numeric_bounds`, `IconSize`
- `dmasm/reload/src/reload.rs`: `new_type`
- `dmasm/reload/src/reload_reparent.rs`: `record_name`
