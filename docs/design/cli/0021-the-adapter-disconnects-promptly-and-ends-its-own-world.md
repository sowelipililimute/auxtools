# Adapter main-thread loop, prompt disconnects, and launched-world termination

The debug adapter runs its loop on the main thread, cuts waits short on disconnect, and always
terminates a world that the session itself launched.

On Linux, `PR_SET_PDEATHSIG` is delivered when the thread that spawned the child exits, not when
the parent process exits. Because the launcher sets it for the world (see
[routing Ctrl+C to the launcher](0026-ctrl-c-goes-to-the-launcher.md)), `serve` runs on the main
thread so the world is not terminated when a worker thread ends.

The adapter handles one request at a time, and the debug server reads no requests while running DM
code, so a pause cannot break into a long evaluation and a stuck world would hold up disconnect.
The stdin reader thread sets `leaving` as soon as it reads a `disconnect` or `terminate` request
(`asks_to_leave`), before the request reaches the loop, and also when stdin closes. The
launcher's interrupt listener sets the same flag before queuing graceful shutdown or termination.
Setting `leaving` inside the loop would be too late while the loop is blocked on the world. Every
adapter request (including connection setup and pause catch-up) checks `leaving`: once it is set,
no further adapter requests are started, and an in-flight `Debuggee::request` waits only until
`LEAVING_TIMEOUT` after the request was sent and then gives up, so a stuck world delays
disconnection only briefly. Incoming heartbeats never extend `LEAVING_TIMEOUT`, so a user can
always disconnect from or interrupt a world stuck inside a long call even while its writer thread
keeps sending heartbeats.

A world launched by this session depends on the adapter to read its output, so on disconnect its
process is terminated even if the client asked not to terminate it. An attached world is ended only
when the client asks. Users who want a world to outlive the session attach to it instead.

## Applies to

- `auxtools-cli/src/adapter.rs`: `serve`, stdin reader thread before `serve`, `asks_to_leave`
- `auxtools-cli/src/cli/launch.rs`: `run`, `interrupts::listen`
- `auxtools-cli/src/debuggee.rs`: `Debuggee::request`, `Debuggee::catch_up_on_pause`, `RESPONSE_TIMEOUT`, `LEAVING_TIMEOUT`
- `auxtools-cli/src/adapter/lifecycle.rs`: `connected`, `configure`, `catch_up_on_pause`, `disconnect`
- `auxtools-cli/src/game.rs`: `pre_exec` in `Game::start`
