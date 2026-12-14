# Type paths where `text2path()` falls short

The assembler turns type paths into values by evaluating `text2path()` in the running world, but
`text2path()` fails or disagrees with DreamMaker in four cases. `AssembleEnv::type_value` handles
the first three, and `ReloadEnv::get_type` handles the fourth when a reload resolves a removed path:

- `/list`, `/savefile`, and `/client`: `text2path()` returns `null` for `/list` and `/savefile`, and
  returns `/client`'s path ID as data for `/client` where DreamMaker-compiled code always uses `0`.
  These three are built directly with data `0`.
- Image types: before a rebooted world starts running, `text2path("/image")` can return `null`, so
  image types are recognized from the type table by having `/image` among their ancestors.
- Added types: `text2path()` caches failed lookups, so a type added by a reload after a failed
  lookup still resolves to `null`. Added types are found in the runtime type table and take their
  tag from the nearest ancestor `text2path()` knows.
- Removed procs: a proc declaration removed by a reload stays in the world, so `text2path()` still
  finds it. When a reload removes every proc a path can name, the path resolves only to a non-proc
  type value, and with none the reload refuses the code that names it.

## Applies to

- `debug_server/src/assemble_env.rs`: `type_value`, `added_type`
- `debug_server/src/hot_reload.rs`: `ReloadEnv::get_type`, `image_type`, `removed_path_type`,
  `removed_proc`
