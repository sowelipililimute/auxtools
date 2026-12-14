# Reading and canceling Windows named pipe I/O

On Windows, named pipes have three constraints: a read cannot time out, `CancelIoEx` cannot cancel
an operation that has not started yet (nor wait for a cancelled one to finish), and cancelling I/O
does not close the pipe handle, so the peer does not see EOF while `Shared` is still held.

To enforce the handshake timeout, `read_hello` reads on a dedicated thread while the caller waits on
a channel with `HELLO_PATIENCE`. On timeout, the caller hangs up, which ends the reading thread.

To close the pipe handle immediately on hang-up without racing active I/O, Windows guards the stream
with an `RwLock` so `Shared::hang_up` never blocks behind an active read while retrying `CancelIoEx`
and drops the handle only once no I/O holds a shared lock. Completed transfers that race hang-up
preserve their byte count so `Read` and `Write` never hide bytes already moved, and only failed
operations map to `NotConnected`. Unix keeps a direct `Stream` because `shutdown(SHUT_RDWR)` cancels
reads and sends EOF without locking.

## Applies to

- `auxtools-cli/src/local.rs`: `read_hello`, `Shared`, `Shared::hang_up`, `Connection`
