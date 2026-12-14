# Standing refusals for edits that require a rebuild

Three kinds of edit fall outside what hot reload applies:

- Edits to `.dms` scripts included by the `.dme`.
- Images named in a reloaded `.dmf` skin that were not named in the built skin.
- A `client/script` that names a resource file, or a build whose `client/script` named one.

The source worker tracks these as standing rebuild-required refusals, recomputing them from the
files after every poll that sees a change and after every reconnection, and reporting them alongside
parse refusals. Because they travel through the same refusal channel as any refused reload, they
appear in the Problems panel and the "Rebuild required" notification, disappear if a file is
restored to its built state (`.dms` files are compared by contents against what they held when the
build was read), and clear once a rebuilt `.dmb` is read.

Reloading `.dms` edits was rejected because the world data stores included `.dms` files as resource
IDs in the client script's file list, and
[client script hot reload](../debug-server/0044-client-script-reload.md) updates only the inline
text field without touching that list. `.dms` files are excluded from resource watching alongside
`.dmf` skins so saving a `.dms` file never reloads it as a resource file. Adding or removing a
`.dms` include is refused the same way as a change to the compiled maps.

A reloaded skin that names new images is still applied to the running world. The skin update takes
effect normally, and only the newly referenced images are missing until a rebuild.

## Applies to

- `auxtools-cli/src/code.rs`: `Code::stand`, `Scripts`, `is_script`, `Code::outstanding`
- `auxtools-cli/src/skin.rs`: `added_images`
- `auxtools-cli/src/script.rs`: `refusal`
- `auxtools-cli/src/reload.rs`: `refuse_other_scripts`
- `auxtools-cli/src/resources.rs`: `Resources::read`
