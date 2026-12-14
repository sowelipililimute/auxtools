# Shared code entries for identical procs and twin test macros

DreamMaker gives procs with identical bytecode a single shared code entry. Locals and parameters are
numbered rather than named in bytecode, so procs differing only in those names share code. In a
world built with `DEBUG`, line numbers are in the bytecode, so two procs share code only if defined
on the same line. The twin test procs are therefore built from macros that define both procs on one
line. For how auxtools handles shared code, see
[breakpoints in shared code](../debug-server/0005-breakpoints-in-code-that-several-procs-share.md).

Two placement rules apply in `reload.dm`:

- Placing a twin macro (`TWINS`, `NAMED_TWINS`, or `PARAM_TWINS`) where a reload shifts its line
  gives the twins different code after that reload, so the test silently stops covering shared code.
  `PARAM_TWINS` sits at the top of `reload.dm` for this reason.
- `TWINS` sits immediately after `breakpoint_target`. A `hot_reload_test` check expects the only
  lines with code from one line before `breakpoint_target`'s `x += 1` through five lines after it to
  be `breakpoint_target`'s, including after a reload moves the proc down. Shortening the lines
  between them brings `var/twin_runs = 0` and `var/twin_waiting = 0` toward that window, which is
  safe only if a constant global initializer records no line. DreamMaker stores constant global
  defaults in the `.dmb`'s variable table rather than the global init proc (see
  [rebooting after a reload runs dmasm's global init proc](../reload/0004-a-reboot-after-a-reload-runs-dmasms-global-init-proc.md)),
  and dmasm's global init omits them, so those lines are most likely safe, not checked against
  DreamMaker's own output.

## Applies to

- `tests/hot_reload_test_host/reload.dm`: `PARAM_TWINS`, `TWINS`, `NAMED_TWINS`
- `tests/hot_reload_test/src/main.rs`: "lines are located where a reload moved them" check
- `tests/debug_test_host/debug_test_host.dm`: `PROFILED_TWINS`
