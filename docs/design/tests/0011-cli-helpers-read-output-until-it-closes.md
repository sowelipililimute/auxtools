# Reading CLI output until stream close or deadline

The CLI test helpers (`chunks_of`, `text_of`) read a command's output in chunks until the stream
closes or a deadline passes. A process started by an `auxtools` command, such as a background
launcher, inherits the command's output streams and can hold them open after the command exits.
Reading until end of stream would wait for that process, while stopping when the command exits can
lose output that is still buffered.

## Applies to

- `tests/support/src/cli.rs`: `chunks_of`, `text_of`
