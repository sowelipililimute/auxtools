# Holding closed socket handles in DreamDaemon on Windows

On Windows, DreamDaemon keeps callbacks for links whose sockets were closed. When Windows reuses a
closed socket's handle, hub traffic can go to a client link, or the hub's 60-second timeout can
close another client's socket.

In a launched world on Windows, `byondcore.dll`'s imports of `wsock32.dll`'s `closesocket` are
replaced. The replacement shuts the socket down immediately with `SD_BOTH` so the connection ends
without releasing the handle, queues the handle, and closes it only after `HOLD`. `HOLD` must stay
longer than the hub's 60-second timeout, though the size of the margin has no recorded reason.

A second close of an already held handle returns `0` without queuing it again, because queuing it
twice would close it twice, the second time after Windows may have reused the handle. Held handles
are closed only when a later `closesocket` call arrives after their hold has passed, with no timer
thread. Setting `AUXTOOLS_HOLD_SOCKETS=0` disables the workaround.

## Applies to

- `debug_server/src/socket_hold_windows.rs`: `install`, `held_close`, `HOLD`, `HOLD_VAR`
- `debug_server/src/launched.rs`: `auxtools_debug_attach`
