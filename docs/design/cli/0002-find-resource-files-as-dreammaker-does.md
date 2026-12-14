# Mapping and resolving resource files as DreamMaker does

The resource watcher maps a file on disk to the running world's resource IDs by joining the `.dmb`
(resource ID to CRC) with the `.rsc` (CRC to names), both documented in
[reading `.dmb` and `.rsc` tables in DreamMaker's order](0001-read-dmb-tables-in-dreammakers-order.md).
Files with identical bytes share a CRC and one resource ID, whereas one file referenced under two
spellings (such as different case) can have two IDs. As a deliberate limit, an edit to one of
several identical files cannot be shown on its own, and appearances using the shared ID do not
update until a rebuild.

## Resolving paths

DreamMaker converts backslashes to forward slashes, then tries the name under the project directory
first and under each `FILE_DIR` in order until an existing file wins. Each path component is matched
exactly first, and otherwise ignoring ASCII case (even on Linux), picking the first matching entry
in sorted order.

Both the CLI watcher and the debug server follow this rule so a reload finds the same file the build
did. The debug server tries the name as given (relative to the world's working directory), then
under each `FILE_DIR` directory sent by the launcher, falling back to the component-wise
case-insensitive search only when the exact path does not exist.

## Matching code references

To find code using an edited resource, dmasm compares names after converting backslashes to slashes
and lowercasing them, and the launcher passes every `.rsc` spelling of the edited file. References
differing only in case or slash direction therefore count as one resource. This is looser than
DreamMaker's exact-match-first rule, and its only effect is that code naming either spelling is
recompiled.

## Applies to

- `auxtools-cli/src/resources.rs`: `Resources::read`, `Resources::replaced`, `resolve`, `existing`
- `auxtools-dm/src/dmb_tables.rs`: `resource_crcs`
- `debug_server/src/assemble_env.rs`: `resource_file`, `resource_paths`, `case_insensitive_path`,
  `RESOURCE_DIRS`
- `dmasm/reload/src/reload/resources.rs`: `normalized`, `Index`
