# How the launcher starts a world

DreamDaemon and DreamSeeker expect any supplied port as the first argument after the `.dmb`, so the
launcher places the port first. Because some worlds load the debug library themselves from
`AUXTOOLS_DEBUG_DLL`, the launcher removes that variable from the world's environment to avoid a
second load.

## Windows entry-point injection and job ownership

Windows has no `LD_PRELOAD`, yet the debug library must load before BYOND runs. The launcher
creates the world process suspended, patches its entry point to jump to a stub written into the
process, and only then resumes it. The stub calls `LoadLibraryW` and `GetProcAddress` at the
addresses the launcher looked up in its own process, which is valid only because both processes are
32-bit and `kernel32` sits at the same address in both. Before resuming at the entry point, the
stub restores the original entry bytes, which is why the entry point is left writable. If
`LoadLibraryW` or `GetProcAddress` fails, the stub skips the export call but still restores the
entry point and resumes.

Before resuming the world, the launcher assigns it to a job object with
`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, tying the world and its child processes to the launcher's
lifetime so `Game::kill` terminates the whole job. If the job cannot be created, limited, or
assigned, the launcher still starts the world instead of failing: it warns that child processes
will not be terminated and that the world will outlive the launcher, and falls back to terminating
by process ID. `windows::Job` is `Send` because its handle is used only to terminate and close the
job, which Windows allows from any thread.

## Applies to

- `auxtools-cli/src/adapter/lifecycle.rs`: `Prepared::of`
- `auxtools-cli/src/game.rs`: `Game::start`, `Game::kill`, `windows::Job`
- `auxtools-cli/src/entry_stub.rs`: `PATCH_LEN`, `entry_patch`, `Stub`
- `auxtools-cli/src/inject.rs`: `attach_on_entry`, `ATTACH_EXPORT`
