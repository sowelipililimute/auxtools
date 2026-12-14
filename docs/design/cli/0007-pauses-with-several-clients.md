# Pause lifetime with multiple clients, watchers, and holds

A pause must end when no client remains to resume it, yet a short-lived CLI command must not release
a pause an editor is inspecting, and a command that pauses may need the pause to outlive it.

## Debugging clients and watchers

Every connection starts as a debugging client, and `Watcher` turns it into a watcher that does not
keep a pause alive:

- When the last debugging client disconnects, the world resumes even if watchers remain.
- A breakpoint pauses only while a debugging client is connected or a hold is active. Otherwise its
  log message is still written and execution goes on.
- A runtime error pauses whenever any connected client's runtime error filter matches, watcher or
  not.

Clients that never debug must send `Watcher`, or they keep a paused world paused until they
disconnect: a session launched without debugging and the read-only CLI commands send it on
connecting, and the reload and reboot waits send it within their own timeout.

## Holds and pause ownership

`HoldPause` keeps the current or next pause alive after the requesting client disconnects and is
dropped if the client disconnects before any pause. Only one holder exists at a time: a later
`HoldPause` from another client takes over, and the hold ends when the pause ends.

`HoldMax` limits how long a held pause lasts without a debugging client (`None`, negative, or
non-finite means no limit). It is stored per client and copied on `HoldPause`, so `HoldMax` must be
sent first. The timer starts at the first moment of the held pause with no debugging client and does
not reset if one connects later. Once expired, the world resumes as soon as no debugging client is
connected, journals `HoldEnded`, and tells every client it resumed. The CLI's pause, step, and
pause-wait commands send `HoldMax` and then `HoldPause` so the world stays paused after they exit.

`Stop::paused_by` lists only the receiving client's own breakpoints at that instruction that asked
for the pause, not its logpoints, so a client can tell its stop from another client's. Because any
client's filter can pause on a runtime error, a CLI wait checks the error against its own filter
before treating the pause as its own. A session launched without debugging gets no stop events, so
it could neither see nor resume a pause it caused, and the adapter refuses `pause` in that mode.

An evaluation runtime stop belongs only to the client that sent `Request::EvalInteractive` (see
[holding and lending the debug server](../debug-server/0053-holding-and-lending-the-debug-server.md)).
Other clients keep seeing the outer pause status from `Request::Status`, receive
`Response::EvalBusy` for conflicting requests, and never inherit the inner pause when the owning
client disconnects.

## Applies to

- `auxtools-protocol/src/messages.rs`: `Request::HoldPause`, `Request::HoldMax`,
  `Request::Watcher`, `Request::EvalInteractive`, `Request::FinishEval`, `Response::EvalBusy`,
  `Stop::paused_by`
- `debug_server/src/server/pause.rs`: `handle_breakpoint`, `let_hold_go`, `inspect_eval_runtime`
- `debug_server/src/server/sessions.rs`: `recv_request`, `remove_client`, `has_debuggers`,
  `Wait::Owner`
- `debug_server/src/server.rs`: `HoldPause`, `HoldMax`, and `Watcher` arms
- `auxtools-cli/src/cli.rs`: `only_looks`, `watch_only`, `unexpected`, runtime arm of the pause wait
- `auxtools-cli/src/cli/hold.rs`: `hold_max`
- `auxtools-cli/src/adapter/lifecycle.rs`: `Lifecycle`
- `auxtools-cli/src/adapter.rs`: `Adapter::pause`
