# The comparison tool's `.dmb` reader

The comparison tool reads DreamMaker's `.dmb` and `.rsc` files with its own reader, separate from
`auxtools-dm`'s, loading the tables dmasm assembles against (strings, types, procs, variables,
prefab instances, and resource IDs) and pairing DreamMaker's procs with the source. The layout is
documented in [reading `.dmb` tables](../cli/0001-read-dmb-tables-in-dreammakers-order.md), and
resource IDs are paired with `.rsc` names by CRC (see
[mapping resource files](../cli/0002-find-resource-files-as-dreammaker-does.md)).

A `.dmb` layout change for a new BYOND build must go into both readers, with new version conditions
added to `read_type` or `read_resources` here. This reader intentionally covers only what BYOND 515
and 516 write and what the tool needs: it rejects a leading `#!` line (the first line must be
`world bin v...`) and refuses strings of 65535 bytes or more (the `auxtools-dm` reader follows the
length continuation).

The string table's byte count and checksum verify the tables before it, while mistakes after it are
caught only partly. If instances or trailing tables fail to parse, or the resource table does not
end exactly at end of file, the tool gets no resource IDs, but procs and variables read wrongly
stay wrong.

## Applies to

- `dmasm/compiler/examples/compare_dreammaker/dmb.rs`: `Dmb::load`, `header_lines`, `read_type`,
  `read_strings`, `read_resources`, `Dmb::read_rsc`
