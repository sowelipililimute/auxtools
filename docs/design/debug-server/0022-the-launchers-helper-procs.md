# The launcher's helper procs

On attach, a hot reload installs helper procs: global procs such as `/proc/auxtools_expr_stub`,
`/proc/auxtools_keepalive`, and the spawn helpers, along with overrides of `/world/New`,
`/world/Reboot`, and `/world/Del` that report to the debugger.

## Preserving world definitions and override order

A global helper the world already declares is not added again, so the world's definition stays. A
world with its own `/proc/auxtools_keepalive` therefore keeps it and cannot run spawned code.

The helper world overrides come after the world's own definitions, and the helper `/world/Del`
calls `..()` first so the world's `Del` runs before it reports. They are excluded from source
override numbering (`Proc::set_apart`) and pinned in the world's proc name map, so a reload that
adds or changes world definitions places them below the helpers and the helpers keep running first.

## Reboot reporting and next-world initialization

BYOND proceeds with a reboot even if `world/Del` throws, and a reboot that proceeds never returns
from `..()` in `/world/Reboot`. When `..()` returns or throws, the world declined the reboot (for
example, its own override did not call `..()`). The helper `/world/Reboot` therefore reports the
reboot before `..()`, and if `..()` returns or throws it reports a decline and rethrows any error.

On a reboot, the helper `/world/Del` arms initialization for the next world, after which a proc
call in the ending world could be taken for the next world's first call.
`shut_down_until_next_world_load` guards against this only when it finds the helper `/world/Del` override (see
[two-stage initialization](../auxtools/0020-when-each-init-stage-runs-and-what-the-world-load-init-waits-for.md)),
so the helper passes its own set-apart override.

## Keepalive loop, spawn stub, and hidden stacks

`/proc/auxtools_keepalive` sets `waitfor = FALSE` and sleeps at once, so calling it during attach
returns immediately. While no spawn is queued, the keepalive loop reads only the length of its
inbox list and makes no proc call, so an idle loop cannot trigger the debugger's initialization in
an ending world during a reboot. Only when the list has entries does it empty the list and call
procs.

Running and sleeping calls keep the bytecode they started with, so each spawn's code is installed
into the one `/proc/auxtools_spawn_stub` just before it runs, even while earlier spawns sleep. The
stub's locals table as first seen is its empty table and is kept as the base of each spawn's own
locals table (see [choosing variable IDs](0032-choosing-var-ids-for-new-locals-and-parameters.md)).

When the launcher owns `/proc/auxtools_keepalive`, sleeping stacks whose frames all run
`/proc/auxtools_keepalive` or `/proc/auxtools_spawned` are hidden from the stack list and the count
of sleeping procs. Sleeping spawned evaluations are not hidden because their stacks include
`/proc/auxtools_spawn_stub`. There can be more than one helper stack: the launcher's loop makes
one, and another appears if another keepalive loop is started (for example, by evaluating
`auxtools_keepalive()`).

## Applies to

- `debug_server/src/launched.rs`: `HELPER_PROCS`, `HELPER_OVERRIDES`, `helper_procs`,
  `add_helper_procs`, `start`, `world_del`, `world_reboot`, `world_reboot_declined`, `spawn_inbox`,
  `spawn_next`
- `debug_server/src/server/spawn.rs`: `spawn_inbox`, `next_spawn`, `set_stub_locals`
- `debug_server/src/server/eval.rs`: queueing of a spawn
- `debug_server/src/hot_reload.rs`: `pin_world_proc`
- `debug_server/src/server/pause.rs`: `Pausing::only_runs_spawns`
