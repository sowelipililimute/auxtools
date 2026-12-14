# Restoring hot reloads, skins, and resources across a reboot

A reboot reloads the `.dmb` (which may have been rebuilt meanwhile and may already contain recent
edits) and clears BYOND's resource cache, losing every earlier resource reload. A reload prepared
before a reboot is not sent (the adapter compares its world generation against the current one), and
its edits are not lost because the source worker's catch-up step prepares them again against the new
world.

After a reboot, the launcher restores changes in order, waiting for `Command::Reloaded` before each
next step:

1. Edited skins and the client script, before releasing the world, so clients logging in get them.
2. The code catch-up reload.
3. Restored resources, which recompile their users against the code that actually applied and so
   must know whether the code reload applied.
4. Releasing the world (`Event::Ready`).

On the world side, restored resources cannot apply before the world loads its own resource cache, so
reloads naming files not in the build wait until the launcher's `/world/New` helper runs (see
[resources before the world has loaded them](../debug-server/0046-resources-before-the-world-has-loaded-them.md)).
Code and variable defaults hold a resource's ID, so code and defaults referring to a reloaded
resource are recompiled in the same reload (see
[reloading a resource file](../debug-server/0047-reloading-a-resource-file.md) for appearances).

Before reading file texts and diffing during catch-up, `catch_up` queries `Watched::unseen` for
files modified on disk that the watcher has not polled yet, filters out skins, scripts, and
resources, and adds the remaining code files to `edited_since_built` and `edited_since_applied`.
With unchanged defines, `diff` uses `edited_since_built` to select unchanged procs to check for
moved lines, and `read_texts` only reads those files. Omitting unseen files would advance
`watching.applied` to the fresh parse without updating debug line numbers for unchanged procs in
those files, leaving the next watcher poll to report no code changes while remapping breakpoints
onto stale lines.

## Applies to

- `auxtools-cli/src/adapter.rs`: `code::Event::Reload` arm of `Adapter::code_event` (generation
  check)
- `auxtools-cli/src/code.rs`: `catch_up`, `Watched::unseen`, `restore_resources`,
  `reload_resources`, and the wait for `Command::Reloaded` in `reload`
- `debug_server/src/launched.rs`: `world_new`
- `debug_server/src/server/reload.rs`: `world_data_loaded`
