# The detached launcher reports one status line and outlives its parent

A launched world needs a launcher for its entire lifetime, because the launcher reads the world's
output and the world is tied to it. When `auxtools launch` runs a world in the background, it
spawns a detached launcher and waits only until the world is up.

- **Single status line and draining:** The detached launcher writes exactly one status line to
  stdout and sends everything else to its log file. After reading that line, the parent keeps
  reading and discarding the child's stdout so a full pipe buffer cannot block the launcher.
- **Startup timeout:** If the status line does not arrive within `COMING_UP`, the parent terminates
  the detached launcher. Because the launcher ends the world when it exits, terminating the
  launcher is enough to stop the world.
- **Surviving the parent:** On Unix, the detached launcher calls `setsid` in `pre_exec`, which
  `pre_exec` allows because `setsid` is async-signal-safe. On Windows, the parent creates it with
  `CREATE_NEW_PROCESS_GROUP`, `CREATE_NO_WINDOW`, and `CREATE_BREAKAWAY_FROM_JOB` when allowed,
  retrying without `CREATE_BREAKAWAY_FROM_JOB` if breaking away is refused.
- **Non-inheritable handles on Windows:** Before spawning, the parent marks its own stdin, stdout,
  and stderr non-inheritable. Otherwise, an inherited stdout pipe would keep the parent's readers
  from ever reaching end of file.
- **Ignoring `SIGPIPE`:** The detached launcher ignores `SIGPIPE` so a reader of its output closing
  cannot terminate the launcher and take the world with it.

## Applies to

- `auxtools-cli/src/cli/launch.rs`: `DETACHED`, `COMING_UP`, both `spawn` functions, `catch`, and
  detached launcher startup
