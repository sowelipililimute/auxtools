# Adding and editing types in BYOND's type table

A type's slot in BYOND's type appearance cache is `NONE` until BYOND first needs it, when BYOND
builds the appearance from the type's current variables. Clearing the slot with
`forget_type_appearance` makes BYOND rebuild it, while existing instances keep their old appearance.

BYOND frees a type's transform and color matrices when it destroys the type, so two types must never
share a matrix pointer (which causes a double free), and copies are allocated with
[BYOND's allocator](0014-byond-tables-are-grown-with-byonds-allocator-and-read-through-their-globals.md).
`copy_type_matrix` deliberately leaks the matrix it replaces because unknown readers may still use
it.

From `515.1641` (`TYPEPATHS`), each type entry also stores its typepath value (8 more bytes) and new
types must be registered for `text2path`. A parent with no typepath yet is registered first so its
tag can be read, and a type is a mob type if its parent's typepath tag is the mob tag. Before
`515.1641`, mob types are found through the mob table.

BYOND caches failed `text2path()` lookups and does not refresh them when types or procs are added,
and auxtools can locate and update that miss cache only on Windows from `515.1641` and Linux from
`515.1644`, through `516.1689` (`NEWEST_CHECKED`), because no newer BYOND build has been released
to check. On other builds, the first hot reload that adds types or procs warns once per world
process.

## Applies to

- `auxtools/src/runtime_tables.rs`: `add_type`, `copy_type_matrix`, `forget_type_appearance`,
  `add_mob_type`, `NONE`, `path_cache`, `recache_path`, `recaches_paths`
- `auxtools/src/registry/builds.rs`: `TYPEPATHS`, `NEWEST_CHECKED`
- `debug_server/src/hot_reload.rs`: `stale_text2path_warning`
