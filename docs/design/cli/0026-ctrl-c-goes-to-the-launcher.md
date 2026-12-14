# Routing Ctrl+C to the launcher instead of the world

Pressing Ctrl+C in a terminal signals every process in the foreground process group, which would
terminate the world without running its shutdown code. The launcher isolates the world from
terminal interrupts so it can catch Ctrl+C and request a clean shutdown instead.

- **Linux:** In `pre_exec`, the world calls `setpgid(0, 0)` to move into its own process group and
  `prctl(PR_SET_PDEATHSIG, SIGKILL)` to terminate if the thread that launched it exits (see
  [adapter main-thread loop](0021-the-adapter-disconnects-promptly-and-ends-its-own-world.md) for
  why that is the main thread). Both calls are async-signal-safe, so running them between `fork`
  and `exec` is sound.
- **Windows:** The world is created with `CREATE_NEW_PROCESS_GROUP` so it ignores Ctrl+C, along
  with `CREATE_SUSPENDED` for library injection (see
  [how the launcher starts a world](0028-how-the-launcher-starts-a-world.md)).
- **Windows console control events:** For close, logoff, and shutdown events, Windows terminates
  the process when the handler returns or its deadline passes, and a closed console terminates it
  regardless. For those events, the launcher's handler therefore waits inside the handler itself
  for the world to finish shutting down.

## Applies to

- `auxtools-cli/src/game.rs`: `Game::start`
- `auxtools-cli/src/cli/launch.rs`: `catch`
