# Hot reload (experimental)

When you save a source or resource file, the auxtools launcher compiles and applies supported
changes directly to a running BYOND world. For installation and launching a world, see
[README.md](../README.md).

## Configuration

Hot reload is enabled by default for launched worlds. Pass `--no-hot-reload` on the CLI or set
`"hotReload": false` in a VS Code launch configuration to disable it.

Give the launcher the same `-D` defines used to compile the `.dmb` (or set `defines` in a VS Code
configuration), and pass `--dme` (or set `dme`) when the project file is not beside the `.dmb`.

## Supported changes

Hot reload supports changes to:

- Proc bodies
- Added or removed procs, verbs, world procs, and global procs (including inserting or removing
  definitions between existing overrides)
- New types, including mobs
- New variables and static locals
- Variable types, defaults, and `static`, `const`, and `tmp` qualifiers
- Proc parameters (including `as` input types and `in` lists) and `set` statements
- Prefabs
- Parent types (`parent_type`)
- Resource files (icons, sounds, and other assets used by the code, including files found through
  `FILE_DIR`)
- `.dmf` skins
- Inline `client/script` text

## Resources, skins, and client scripts

Saving a referenced icon, sound, or other resource file reloads it, and existing appearances,
overlays, images, and mouse pointers redraw with the updated file. Values that already hold the old
file (variables, lists, `/icon` and `/sound` datums, icons made with `icon()`, and files already
sent to clients) keep it until they are recreated or resent, or until you rebuild the `.dmb`.

Edits to the last `.dmf` file included by the `.dme` or to inline `client/script` text apply when
clients log in and persist across reboots. To update connected clients, run `auxtools reconnect` on
the CLI or **auxtools: Reconnect Clients** in VS Code, though both reboot the world instead when
DreamSeeker hosts it.

Hot reload does not apply edits to `.dms` files, changes to `.dms` includes, or `client/script`
values that name a resource file, and reports each as requiring a rebuild. A reloaded skin that adds
new images still applies, with those images reported the same way. Rebuild the `.dmb` to apply
them.

## Reboots, rebuilds, and running code

Calls already running when you save finish on the old code. Existing objects keep their verbs and
built-in defaults, while new objects get the updated defaults.

Changing the initializer of an existing global or static variable takes effect after a
`world.Reboot()` (`auxtools reboot` on the CLI, or **Reboot** in VS Code). Active reloads are
reapplied automatically after a reboot.

When hot reload cannot apply an edit, the launcher reports it along with whether it needs a reboot
or a rebuild (rebuilding the `.dmb` and restarting the world). If earlier steps of a reload succeed
and a later step fails, the reload is partially applied and the world runs a mix of old and new
code. The launcher lists the failed steps and `auxtools wait reload` exits with code `1`. Rebuild
the `.dmb` and restart the world to load all changes cleanly.
