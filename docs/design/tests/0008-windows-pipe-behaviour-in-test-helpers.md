# Handling Windows named pipe behavior in test helpers

Test helpers and fake servers that use Windows named pipes work around four Windows pipe behaviors:

- A pipe server can miss a client that disconnects before being accepted, so `launcher_test`'s
  `StandIn` wakes its listener on drop by connecting to it and retrying (bounded) until the listener
  thread ends, rather than connecting once.
- Switching a pipe to nonblocking mode can fail with `ERROR_PIPE_BUSY` once data has been written to
  it. The support crate's stand-in (`World::serve`) calls `set_nonblocking` before writing its
  hello, because writing the hello first causes intermittent failures on Windows.
- A nonblocking pipe returns zero bytes both when empty and when closed. On Windows, the stand-in's
  reader treats a zero-byte read as "nothing yet" and reads again until the test closes the
  connection. Treating it as end of stream ends the connection while the launcher is still talking.
- On Windows, the client's end of a named pipe closes only after the server has read the client's
  last request. The debug library reads every request, so the fake servers in `local.rs`'s unit
  tests read every request too. `chatty`, which sends events nonstop, reads on a separate thread
  while writing so a client's pipe closes the same way it does with a real world.

## Applies to

- `tests/launcher_test/src/main.rs`: `Drop` for `StandIn`
- `tests/support/src/standin.rs`: `World::serve`
- `auxtools-cli/src/local.rs`: `chatty` and the other fake servers in the `tests` module
