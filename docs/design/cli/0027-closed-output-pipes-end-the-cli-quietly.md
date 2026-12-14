# Exiting quietly when an output pipe closes

When piped output is closed early (such as with `| head`), writes fail. Rust ignores `SIGPIPE` by
default so writes return errors, and `print!` panics on a failed write.

On Unix, the CLI restores the default `SIGPIPE` action at startup so a closed pipe ends the process
quietly. Windows has no equivalent signal, so the CLI writes through `say!` and `say_part!`, which
exit quietly on a failed write instead of panicking. The detached launcher is the one exception: it
keeps `SIGPIPE` ignored because the running world depends on it (see
[the detached launcher](0025-the-detached-launcher.md)).

## Applies to

- `auxtools-cli/src/cli.rs`: `say!`, `say_part!`, `say`, `run`
