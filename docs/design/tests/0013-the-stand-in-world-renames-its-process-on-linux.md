# The stand-in world entry point and Linux process rename

The stand-in world is the test binary itself, re-invoked with `--exact world_process_entry`
(`PROCESS_TEST`) and `AUXTOOLS_STANDIN` (`PROCESS_VAR`) set. For a launch, it is hard-linked or
copied into a fake BYOND directory as `bin/DreamDaemon` (`bin/dd.exe` on Windows).

`world_process_entry` in `auxtools-cli/tests/standin.rs` is marked `#[test]` only so it can serve
as that entry point, returning at once unless `AUXTOOLS_STANDIN` is set. Removing it because it
looks like an empty test breaks every test that starts a world through the stand-in.

On Linux, `world_process` renames its process to `standin-world` by writing `/proc/self/comm`
before connecting. `auxtools list` and commands given no PID connect to every process whose `comm`
is `DreamDaemon` (`server_processes`). Without the rename, another suite's command would connect to
the stand-in, and the stand-in's test would take that connection for the launcher's.

On Windows, the stand-in stays named `dd.exe`, and whether a command given no PID connects to it
there has not been checked.

## Applies to

- `tests/support/src/standin.rs`: `world_process`, `launch_arguments`, `PROCESS_TEST`, `PROCESS_VAR`
- `auxtools-cli/tests/standin.rs`: `world_process_entry`
- `auxtools-cli/src/local.rs`: `server_processes`
