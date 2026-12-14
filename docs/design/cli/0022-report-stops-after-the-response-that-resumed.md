# Ordering stop events after resume responses

VS Code treats the response to a step or continue request as "the world is running". A `stopped`
event that arrives before that response is overwritten, so the client shows the world running while
it is paused.

Stops reach the debug adapter as `Input::Stopped` and are reported only after the response to the
resuming request. A stop the world sent before answering that request belongs to the earlier pause
and is dropped: `Debuggee::stopped_at` ignores stops numbered at or before `resumed_after`. When
a step leaves the top of the stack without pausing, the world sends `StepEnded` and the adapter
emits no event, because the client already shows the world running.

When entering or leaving an evaluation runtime stop, `Debuggee` records the response's event
watermark in `ignore_events_until` so queued outer `Stopped` or `Resumed` events from before
`EvalPaused` or `EvalFinished` cannot overwrite the evaluation stop or its restored outer state.
When leaving an evaluation runtime stop via `continue`, `cancel`, or `#abandon`, the adapter sends
the response to that triggering request first, then the deferred `evaluate` response, and only then
the restored outer `stopped` event (or `continued` when abandoning a running-world evaluation) so
the client never overwrites the restored outer stop.

## Applies to

- `auxtools-cli/src/debuggee.rs`: `ToAdapter::input`, `Debuggee`, `Debuggee::stopped_at`,
  `Debuggee::resumed`, `Debuggee::enter_eval_stop`, `Debuggee::leave_eval_stop`,
  `Debuggee::request_interactive`
- `auxtools-cli/src/adapter.rs`: `Input::Stopped` arm of the adapter loop,
  `Adapter::finish_evaluation`, `Adapter::unsolicited_eval_finished`
- `auxtools-protocol/src/messages.rs`: `Response::StepEnded`, `Response::EvalPaused`,
  `Response::EvalFinished`
