# Resources before the world has loaded them

A launched world's debugger attaches before BYOND loads the world's resources, whereas any other
world loads the debug library after its resources are loaded. Calling `fcopy_rsc()` before
resources load allocates cache IDs that BYOND later reuses for other files from the build.

Until resources are loaded, the assembler never calls `fcopy_rsc()`. Instead, it finds a file's ID
by content, looking up its BYOND CRC (`byond_crc`) in the `.dmb`'s resource table. `built_file`
reads the names of in-use records in the `.rsc` next to the `.dmb` to tell which files came with
the build. Both files come from the command line captured at attach (see
[attaching to a launched DreamDaemon](0021-attaching-to-a-launched-dreamdaemon.md)), and their
layouts are in [reading `.dmb` tables](../cli/0001-read-dmb-tables-in-dreammakers-order.md).

Resources count as loaded unless the launch path says otherwise: the launcher's attach marks them
loading, the helper `/world/New` marks them loaded, and a world without that hook is marked loaded
at once. `world/New` runs once the world has read its data and before any client logs in. Because
the helper `/world/New` reports before `..()` (before the world's own `New`), waiting reloads apply
before any client can see the world.

While resources are not loaded, a reload waits if it names a file not in the build or carries
resource files to reload (built or not). Once one reload waits, every later reload waits too, so
reloads always apply in the order sent.

## Applies to

- `debug_server/src/world_resources.rs`: `LOADED`, `loading`, `loaded`, `built_id`, `not_built`,
  `built_file`, `read_names`
- `debug_server/src/assemble_env.rs`: `get_resource_index`
- `debug_server/src/server/reload.rs`: `waiting_reloads`, `world_data_loaded`
- `debug_server/src/launched.rs`: `start`, `world_new`
