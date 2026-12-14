# Rebuilding the global init proc for reboots after a hot reload

DreamMaker stores constant defaults of global and static variables in the `.dmb`'s variable table
and generates one proc to initialize the rest before the map is created. After a hot reload, the
world still holds the build's table and init proc, so a reboot would restore the old values. The
reload therefore compiles its own global init proc (`GlobalInit`) for the world to run on reboot.

If `GlobalInit` fails to compile, changed initializers require a rebuild instead of a reboot (see
[all-or-nothing hot reloads and deferred changes](0001-a-reload-is-applied-whole-or-not-at-all.md)).
Its code first writes changed variable-table defaults (setting any default that is now computed to
`null`), then runs computed initializers in
[dmasm's initializer order](0005-dmasm-orders-global-initializers-its-own-way.md).

`owners` has one entry per `SetVar` in the code, in order: `Some(StaticOwner { proc, new })` for a
proc static (`new: false` with the running world's proc key for an existing proc, or `new: true`
with the new snapshot's proc key for a proc added by the reload), or `None` for a global or type
static. The world uses `owners` to find each static's slot in the right override (see
[finding the slots of statics and consts](../debug-server/0042-finding-the-slots-of-statics-and-consts.md)).

Before old and new initializers are compared, `renumber_old_statics` renumbers old proc statics to
the new snapshot's proc keys and the numbers of the new statics they match by enclosing blocks (see
[matching `static` and `const` locals by enclosing blocks](0016-static-and-const-locals-are-matched-by-their-blocks.md)),
including statics in scope of those initializers. An unmatched old static receives a number no new
static uses, and a static of a removed proc receives no proc. Each new static's initializer is
therefore compared with the old initializer of the static it matches, not with whichever static held
its number before.

## Applies to

- `dmasm/reload/src/reload/global_init.rs`: `GlobalInit`, `StaticOwner`, `owners`,
  `renumber_old_statics`, `global_init_proc`
