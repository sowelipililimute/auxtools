# Connecting to worlds over local sockets

The debug library listens on a local socket (a named pipe on Windows) named `auxtools-debug-{pid}`.
Clients retry during startup and enforce deadlines at every stage to handle loading worlds, stalled
instructions, and exiting processes.

- **Startup and reboots:** Nothing listens before the debug server first starts in the process, so a
  loading world looks like one that has not started. `when_listening` retries until it connects, the
  process exits, or the caller's deadline passes. The listener then lives for the whole process:
  during a reboot it still accepts connections and sends the hello, and the connection waits until
  the next world's server takes it.
- **Named pipes:** Opening a named pipe waits only a bounded time for a pipe instance because a
  shutting-down world may never open another.
- **Handshake deadline:** The listener sends the hello as soon as it accepts, whatever the world is
  doing, so only a stopped process misses `HELLO_PATIENCE`.
- **Unavailable worlds:** A world whose debugger cannot serve sends
  `Response::Unavailable { reason }` after the hello and then `Disconnect`. Clients report the
  reason and leave the world alone, and it keeps running without the debugger.
- **Request deadlines and transport liveness:** The server answers only between DM instructions, so
  a world inside a long native call or a single long instruction cannot reply until it returns. Each
  accepted connection starts its writer thread right after `Hello`, before the world processes
  `Event::Connected`, and emits unsolicited `Response::Heartbeat` events every `HEARTBEAT_INTERVAL`
  without counting them toward `written` or `events_read`. In the debug adapter, each heartbeat
  after a request was sent renews its `RESPONSE_TIMEOUT` inactivity deadline, so a live busy world
  does not time out while its transport stays responsive, while a blocked or dead writer stops
  sending heartbeats and times out. Heartbeats prove only that the server's I/O thread is alive and cannot tell a long
  native call apart from a permanently hung DM instruction. Standalone CLI requests and probes ignore
  heartbeats and keep their own fixed absolute deadlines (`PROBE_PATIENCE`, `DEFAULT_RESPONSE_TIMEOUT`).
- **Quiet reconnects:** After a disconnect it did not ask for, the adapter says once that it is
  waiting to reconnect (nothing while shutting down or rebooting), then retries quietly until it
  connects or the process exits. An exiting process can still accept connections and close them at
  once, which counts as a failed attempt.
- **Linux zombies:** On Linux, `kill(pid, 0)` succeeds for a zombie, and the launcher reaps only its
  own children, so `alive` also reads `/proc/PID/stat` and treats state `Z` as exited.
- **Receive deadlines:** `std`'s `Receiver::recv_timeout` returns a queued message even after its
  timeout has passed, so `Client::next` checks the deadline itself before each receive. Otherwise a
  world that keeps sending events would keep a caller reading past its deadline.

## Applies to

- `auxtools-protocol/src/hello.rs`: `world_socket_name`
- `auxtools-protocol/src/messages.rs`: `Response::Unavailable`, `Response::Heartbeat`
- `auxtools-cli/src/local.rs`: `connect_to`, `connect`, `open`, `read_hello`, `HELLO_PATIENCE`,
  `PROBE_PATIENCE`, `probe`, `alive`
- `auxtools-cli/src/client.rs`: `when_listening`, `LISTEN_INTERVAL`, `Client::next`, `Listener::heartbeat`
- `auxtools-cli/src/debuggee.rs`: `RESPONSE_TIMEOUT`, `inactivity_deadline`
- `auxtools-cli/src/adapter/lifecycle.rs`: `connect`, `connection_closed`
- `debug_server/src/server/sessions.rs`: `Acceptor`, `refuse_on`, `take_events`, `serve`,
  `HEARTBEAT_INTERVAL`, `Sessions::writer`
