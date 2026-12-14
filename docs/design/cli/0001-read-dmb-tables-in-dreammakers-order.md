# Reading `.dmb` and `.rsc` tables in DreamMaker's order

Resource hot reload needs the `.dmb` resource table (resource ID to CRC). Because it is last and a
`.dmb` stores no table lengths, `resource_crcs` parses every earlier table field by field in
DreamMaker's order. The reader never guesses on a layout mismatch: it fails if the string table's
byte count differs from `string bytes`, if the string checksum disagrees (checked only when `major`
≥ 468), or if the resource table does not end at end of file, so a newer format that adds or moves a
field before the resource table errors instead of returning wrong CRCs.

## Header and IDs

A `.dmb` may begin with a `#!` line, then `world bin vMAJOR` and `min compatibility vLHS ...` before
the binary body. Every `lhs` threshold below compares against `lhs` (the first number on the second
line), not the BYOND build that compiled the world. All numbers are little-endian. An "id" (an ID or
count) is 4 bytes when flags bit `0x40000000` (bit 30) is set and 2 bytes otherwise, and flags bit
`0x80000000` (bit 31) adds one `u32` after the flags. A missing object ID is written as `0xFFFF` in
either width (the comparison tool's reader in `compare_dreammaker/dmb.rs` also accepts
`0xFFFFFFFF`).

## `.dmb` table layout

`resource_crcs` skips each earlier table through named helpers in DreamMaker's order. Rows marked
`unnamed` are fields whose meaning is not recorded anywhere.

| Part | Field | Size | Present when |
| --- | --- | --- | --- |
| Flags | flags | u32 | always (bit `0x40000000` sets large ids) |
| | unnamed | u32 | flags bit `0x80000000` is set |
| Map | x size, y size, z size | u16 each | always |
| | runs: turf, area, extra turfs | 3 ids | repeated until copy counts cover x × y × z cells |
| | copies | u8 | after each run (0 is an error) |
| | string bytes | u32 | always (sum of each string's length plus 1) |
| Types | count | id | always |
| | path, parent, name, desc, icon, icon_state | 6 ids | each type |
| | dir | u8 | each type |
| | unnamed | u8, then u32 if `0x0F` | `major` ≥ 307 |
| | text | id | each type |
| | maptext | id | `lhs` ≥ 494 |
| | maptext width and height | 4 bytes | `lhs` ≥ 494 |
| | maptext_x, maptext_y | 4 bytes | `lhs` ≥ 508 |
| | suffix | id | each type |
| | unnamed | u32, and another u32 when `lhs` ≥ 514 | `major` ≥ 306 |
| | unnamed | u8 | `major` < 306 |
| | verbs, procs, init proc, initialized vars, vars | 5 ids | each type |
| | unnamed | id | `lhs` ≥ 514 |
| | layer | u32 | `major` ≥ 267 |
| | transform flag | u8 | `lhs` ≥ 500 |
| | transform | 24 bytes (6 floats) | transform flag is not 0 |
| | color matrix flag | u8 | `lhs` ≥ 509 |
| | color matrix | 80 bytes (20 floats) | color matrix flag is not 0 |
| | overriding vars | id | `major` ≥ 306 |
| Mobs | count | id | always |
| | path, key | 2 ids | each mob |
| | flag | u8 | each mob |
| | sight flags, see_in_dark, see_invisible | 6 bytes | flag is `0x80` or more |
| Strings | count | id | always |
| | length parts | u16 each | each string (obfuscated, see below) |
| | text | the length | each string (obfuscated, see below) |
| | checksum | u32 | `major` ≥ 468 |
| Misc | count | id | always (ID lists and proc bytecode) |
| | n, then n ids | u16, then n ids | each entry |
| Procs | count | id | always |
| | path | id | large ids, or `major` ≥ 224 |
| | name, desc, category | 3 ids | each proc |
| | verb src (range and kind) | 2 bytes | each proc |
| | flag | u8 | each proc |
| | unnamed | 5 bytes | flag bit `0x80` is set |
| | bytecode (misc index), locals, parameters | 3 ids | each proc |
| Vars | count | id | always |
| | tag and data (u8 tag, u32 value) | 5 bytes | each var |
| | name | id | each var |
| | unnamed | u32 | once after the var table, when `lhs` ≥ 512 |
| World init procs | count, then that many ids | id each | always |
| Instances | count | id | always |
| | tag and data (u8 tag, u32 value) | 5 bytes | each instance |
| | init proc | id | each instance |
| Map extra turfs | count | u32 | always |
| | cells since the last | u16 | each entry |
| | turf | id | each entry |
| World settings | 7 ids, u32, 2 ids | | always |
| | 4 bytes | | `lhs` > 514 (strictly greater) |
| | 4 bytes, u8, 1 id, u16 n and n ids, u16, 2 ids, 8 bytes, u16, 5 ids, 6 bytes | | always |
| Resources | count | id | always |
| | crc | u32 | each resource |
| | type | u8 | each resource |

World settings hold the world's `mob`, `turf`, `area`, `name`, and other settings. In DreamMaker's
output they precede the skin, except `icon_size` and `map_format`, which follow it. Which skipped
field corresponds to which setting is not recorded and is unverified.

## Strings and BYOND's CRC

Each 16-bit string length part is XORed with its own offset truncated to 16 bits, measured from the
start of the `world bin` line so any leading `#!` line is excluded. A part of `0xFFFF` is followed
by another part added to it. Text bytes are XORed with a key starting at the first text byte's
offset (low 8 bits) and adding 9 per byte, wrapping at 256.

The string checksum is BYOND's CRC over the decoded bytes of every string in order with a `0` byte
after each string, and the sum of `(length + 1)` over all strings must equal `string bytes`. BYOND
uses one 32-bit CRC algorithm for both resource CRCs (stored in the `.dmb` resource table) and the
string checksum: MSB-first, polynomial `0xAF`, initial value `0xFFFFFFFF`, with no final inversion.

## `.rsc` records

A `.rsc` file is a sequence of little-endian records with fields at byte offsets `0` length (`u32`),
`4` in-use (`u8`), `5` type (`u8`), `6` CRC (`u32`), `10` time (`u32`), `14` time (`u32`), `18` data
length (`u32`), `22` NUL-terminated name, and then `data length` bytes of data. `length` excludes
itself and the in-use byte, so the next record starts `5 + length` bytes after the current one.
Names use backslashes. The shared reader in `auxtools-dm` keeps the stored spelling and every
in-use occurrence, skipping free records (`in-use == 0`), records with fewer than 19 bytes from
the in-use byte onward (no room for a name's NUL), and empty names. The debug server converts
backslashes to forward slashes and deduplicates, while the CLI groups spellings by CRC and
converts slashes only when resolving a name to a file. One CRC can appear in several `.rsc`
records under different names when one file has two spellings.

## Applies to

- `auxtools-dm/src/dmb_tables.rs`: `resource_crcs`, `header`, `Reader`, `byond_crc`, `crc_byte`,
  `crc_table`
- `auxtools-dm/src/rsc.rs`: `ResourceName`, `names`
- `auxtools-cli/src/resources.rs`: `rsc_names`, `Resources::read`
- `debug_server/src/world_resources.rs`: `read_names`, `read_built`
- `dmasm/compiler/examples/compare_dreammaker/dmb.rs`: `object`
