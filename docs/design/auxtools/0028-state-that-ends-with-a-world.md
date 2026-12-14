# State that ends with a world

Because a [`Byond`](0027-the-byond-token.md) token does not guarantee a live world, world shutdown
releases all per-world state auxtools holds: the `byond_string!` names, the bytecode records, the
local names, the hooks, the every-call observers, the proc lookup, the variable-name table (for
`variable_names`, see
[two-stage initialization](0020-when-each-init-stage-runs-and-what-the-world-load-init-waits-for.md)),
and any held value releases. Code that reads this state checks that it is present and returns
`ErrorKind::NoWorld`, `HookFailure::NoWorld`, `None`, or an empty `Vec` otherwise.

- **Names.** A `byond_string!` name holds no BYOND data of its own, only a per-world ID that world
  shutdown clears, so a name kept across shutdown cannot dangle and returns `ErrorKind::NoWorld`
  instead.
- **Procs.** The proc lookup is `None` between worlds. Hooking and `Byond::proc_by_id` both require
  it (`tables_live`), which prevents a `Proc` kept from an earlier world from hooking whatever proc
  takes its ID while no world is initialized. `Proc::call` and the other operations on `Proc` check
  only that the proc's entry exists.
- **Observers.** World shutdown and failed initialization clear all four observers in
  `auxtools::internals::observers` (`clear`), and setting one while no world is initialized returns
  `HookFailure::NoWorld` (`armable`). See [every-call observers](0033-every-call-observers.md) for
  what stays set across worlds.
- **Held releases.** `auxtools::internals::held_releases` (an internal module not covered by semver)
  lets a caller defer `Value` releases (see
  [holding and lending the debug server](../debug-server/0053-holding-and-lending-the-debug-server.md)
  for why the debug server does this). While any `HeldReleases` returned by `hold` is live,
  `Value`'s `Drop` records non-string raw values instead of calling BYOND's `dec_ref_count`.
  Strings (`ValueTag::String`) are still released immediately because releasing a string cannot run
  DM (strings have no `Del()`), and code that counts a string's references right after a release
  depends on it. Calling `release_held` when no `HeldReleases` is live releases the recorded values
  in order, stopping and forgetting the remaining ones if a release runs a `Del()` that ends the
  world. At a world end (`forget_world` via `world_ended`), all recorded values are forgotten rather
  than released because they name the ended world's objects. Once the world has ended while a
  `HeldReleases` is live (`WORLD_ENDED_WHILE_HELD`), all dropped values (including strings) are
  recorded rather than released because they were taken in the ended world, and they are forgotten
  instead of released. That state ends at whichever comes first: `release_held` running with no
  `HeldReleases` live (which forgets what was recorded), or the next `hold` starting with no
  `HeldReleases` live (which forgets anything still recorded from the ended world first, so the next
  world's first batch is not forgotten if `release_held` is never called, for example when BYOND is
  no longer available after a full shutdown). When no `HeldReleases` is live, `Value`'s `Drop`
  releases immediately, so a library that never calls `hold` sees no change.

A failed initialization (a failed `auxtools_init` or a failed world-load initialization) releases
the same per-world state rather than leaving names interned or hooks live. When the failure happens
in an `#[init(library)]` or `#[init(world)]` callback, rollback (`roll_back_world`) matches
`auxtools_shutdown`: it drops work queued with `run_on_byond_thread`, runs `#[shutdown(world)]`
callbacks so an earlier callback that stored a value can release it, and clears all per-world state.
When the failure happens earlier in the per-world stage, before any `#[init]` callback runs, it
clears the per-world state without running `#[shutdown(world)]` callbacks. In every case, nothing
remains to shut down, so `auxtools_shutdown` afterward returns `FAILED (already shut down)`. See
[two-stage initialization](0020-when-each-init-stage-runs-and-what-the-world-load-init-waits-for.md)
for how failed initialization resets the stage and handles retries.

`Value`'s `Drop` releases a reference only for the tags BYOND counts (not `null` or numbers), so
values made without BYOND never call into it.

## Applies to

- `auxtools/src/var_name.rs`: `VarName`, `IntoVarName`, `forget_all`
- `auxtools/src/proc.rs`: `TABLES`, `tables_live`, `clear_procs`
- `auxtools/src/hooks.rs`: `Proc::hook`, `hook_path`, `HookFailure`
- `auxtools/src/observers.rs`: `clear`, `armable`
- `auxtools/src/byond.rs`: `Byond::proc_by_id`
- `auxtools/src/raw_types/strings.rs`: `variable_name`
- `auxtools/src/value.rs`: `counts_references`, `Value`
- `auxtools/src/held_releases.rs`: `hold`, `release_held`, `HeldReleases`, `world_ended`,
  `WORLD_ENDED_WHILE_HELD`
- `auxtools/src/lib.rs`: `shutdown_partial`, `forget_world`, `roll_back_world`
