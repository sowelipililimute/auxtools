# Two-stage initialization, world-load deferral, and failed initialization

auxtools initializes in two stages: the full initialization (locating BYOND's functions and
installing detours) lives for the process, while the partial initialization runs per world and ends
with a partial shutdown.

- **Per-world `variable_names`.** BYOND allocates a fresh `variable_names` table for each world, so
  `resolve_partial` reads the table and its count on every partial initialization and shutdown
  clears both. Caching it from the full initialization would point at the previous world's table.
- **Init function order.** `#[init(library)]` callbacks always run after the partial stage and
  before `#[init(world)]` callbacks, so the proc table and compile-time hooks are ready. With
  `init_on_world_load`, the full stage runs early and its callbacks wait for the partial stage at
  the first call on the world.
- **Waiting for world load.** While a world loads, BYOND runs `InitVarRecorder` calls and, when the
  world has a map, one call per map area and turf (with that area or turf as `src` and proc ID
  `0xFFFF`) while loading the map. BYOND holds live pointers into the type table during both phases,
  so deferred initialization that grows and reallocates the type table (such as restoring hot
  reloads that add types) would free the old table under those pointers. The first call afterward
  has the world as `src` (global initialization), followed by map atoms' `New()` and `world/New()`.
  While a world-load initialization is pending, `on_proc_call` skips every call whose `src` is not
  `ValueTag::World` for both the initialization and queued `run_on_byond_thread` work (which may
  call DM procs), letting map loading finish while still running early enough for restored hot
  reloads to apply to map atoms' `New()`. At the first call on the world, queued work runs before
  the initialization. Once no world-load initialization is pending, queued work runs at every proc
  call. After `shut_down_until_next_world_load` with an added proc, deferred initialization also
  waits until that proc's entry is gone or has changed so it does not run in the world that is
  still ending.
- **Retrying failed initialization.** A failed `auxtools_init` does not lock out retries, with one
  exception: if a failed attempt cannot disable the detours it installed (or undo a partial detour
  install), every later attempt in the process fails with
  `FAILED (an earlier failed initialization could not remove auxtools' detours)`. Retrying over
  BYOND functions whose first instructions are still patched would make the first proc call loop
  forever. Where the failure occurs determines which stage repeats: a failure in the process-wide
  stage disables the detours that attempt installed, releases the extra Windows library reference
  for a library unpinned with `pin_dll!(unsafe false)`, and leaves the stage at full. A failure in
  the per-world stage or an `#[init]` callback rolls back per-world state (see
  [state that ends with a world](0028-state-that-ends-with-a-world.md)) and returns the stage to
  partial. Calling `auxtools_init` from a thread other than BYOND's fails without changing state, so
  an already initialized world stays initialized. `#[init(library)]` callbacks run on the first
  initialization after the library loads and the first after `auxtools_full_shutdown`, and retries
  re-run all of them (including any that already returned `Ok`) until one attempt completes them
  all. Once they have succeeded, a later failure (for example in `#[init(world)]`) does not re-run
  them. Once installed, the instruction hook is never removed (neither by shutdowns nor by a failed
  initialization), and later attempts reuse it. With `init_on_world_load`, a failure goes to
  `WorldLoad`'s `failed` callback and nothing retries world-load initialization automatically.
  Because the stage is back at partial, `Byond::shut_down_until_next_world_load` and
  `Byond::shut_down_with_world` do nothing afterward, and a DM `auxtools_init` call runs the
  per-world stage again without `prepare`.
- **Versioned struct layouts.** Some BYOND structs that auxtools reads (`ProcInstance`'s inner part
  and `ExecutionContext`, the frame) change layout by BYOND version and build: `ExecutionContext`
  has separate layouts before BYOND 516, on 516 Linux and Windows builds before 516.1668, and on
  Windows builds from 516.1668 onward, while `ProcInstance` uses the older layout before BYOND 516.
  `#[versioned]` structs pick their layout once (with a `Once`), at whichever comes first: the start
  of an initialization (`init_with`, right after the library stage has read the BYOND version and
  before anything else in that initialization runs) or the first time BYOND enters one of auxtools'
  detours (`Byond::entered_by_byond`). Under `init_on_world_load`, detours hand out tokens before
  the world-load initialization runs, covering `run_on_byond_thread` work at proc calls,
  `#[runtime_handler]` callbacks, and the debug server's runtime handler, which reads frames during
  the procs BYOND runs while loading the world. By the time BYOND enters a detour, the dynamic
  loader has run every constructor, so every `inventory` registration is present. Layouts cannot be
  picked in `version::init` itself: a library preloaded into DreamDaemon before the world loads
  (such as the debug server) calls `init_on_world_load`, and therefore `version::init`, from its own
  constructor, before every `inventory` registration has run. Picking layouts there would miss
  registrations that have not run yet. They cannot run as world-stage init functions either because
  frames can be read before the world stage finishes: a failed first `auxtools_init` releases the
  world's state (which walks the active frames), and `#[init(library)]` callbacks can call hooked
  procs whose hooks read the frame. Picking the layout later would leave those reads using the
  newest layout and reading wrong offsets on BYOND 515, on Linux, and on Windows builds before
  516.1668.
- **Lifecycle transitions.** Only one lifecycle transition runs at a time. `auxtools_init` and
  `internals::init_auxtools` (which it calls), `auxtools_shutdown`, `auxtools_full_shutdown`, the
  world-load initialization, `init_on_world_load`, and the `Byond` shutdown methods acquire a
  transition flag (released by a drop guard when they return). While the flag is held, the DM entry
  points return `FAILED (...)`, `internals::init_auxtools` and `init_on_world_load` return an error,
  and the `Byond` shutdown methods do nothing. These
  transitions run library callbacks (`WorldLoad::prepare`, `#[init]`, and `#[shutdown]`) with a
  token before the initialization stage reflects the transition. Without the guard, a callback
  starting another transition would re-enter: a `#[shutdown(world)]` callback that shuts the world
  down again would recurse until the stack overflows, and a full shutdown run from inside a world
  shutdown would have its stage overwritten afterward, leaving the detours off while auxtools looks
  initialized.

## Applies to

- `auxtools/src/symbols.rs`: `resolve_partial`
- `auxtools/src/version.rs`: `select_layouts`, `VersionedInit`
- `auxtools-impl/src/versioned_struct.rs`: `generate_init_fn`
- `auxtools/src/bytecode_manager.rs`: `shutdown`
- `auxtools/src/lib.rs`: `init_with`, `try_init_with`, `init_full`, `FAIL_NEXT_PROCESS_INIT`,
  `unpin_dll`, `init_on_world_load`, `shut_down_until_next_world_load`,
  `LIBRARY_INIT_FUNCS_PENDING`, `WORLD_LOAD_PENDING`, `ENDING_WORLD`, `on_proc_call`,
  `shutdown_partial`, `roll_back_world`, `auxtools_init`, `init_auxtools`, `Transition`,
  `IN_TRANSITION`, `auxtools_shutdown`, `auxtools_full_shutdown`, `shut_down_with_world`
- `auxtools/src/internals.rs`: `init_auxtools`
- `auxtools/src/hooks.rs`: `remove_failed_detours`, `detours_stuck`
- `auxtools/src/byond.rs`: `Byond::entered_by_byond`
- `tests/auxtest_host/auxtest_host.dm`: `do_tests`, `auxtest_failed_init`,
  `auxtest_failed_library_init`, `auxtest_shut_down`
- `tests/auxtest/src/lib.rs`: `auxtest_fail_next_init`, `auxtest_fail_next_library_init`,
  `count_library_init`, `auxtest_init_from_rust`
