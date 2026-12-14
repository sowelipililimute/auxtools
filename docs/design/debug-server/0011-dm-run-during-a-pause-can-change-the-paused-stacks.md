# DM run during a pause can change the paused stacks

DM code run while the world is paused (breakpoint and data breakpoint conditions, log messages,
evaluations, reloads, skin and script changes, reconnects, and spawns) can end procs, start procs,
or end a sleeping frame by deleting its `src`. The paused call stacks are therefore invalidated
after every DM run and read again when next needed.

- A breakpoint's claim is looked up again after its condition runs, because the condition can
  remove the breakpoint.
- Before writing results back into a selected frame, an evaluation checks with `frame_is_live` that
  the frame is still live.
- Post-evaluation stack invalidation checks whether `pause.state` is still present rather than
  unwrapping it, because panic recovery during a lent evaluation inspection clears the pause state
  before the evaluation returns.
- If paused callers have active `try` handlers, BYOND delivers errors from an evaluation to their
  `catch` once execution resumes. `hide_tries` clears every throw handler on the running stack
  before each evaluation and each reload initializer, and `show_tries` restores them afterward only
  if the world did not end during the call.

## Applies to

- `debug_server/src/server/breakpoints.rs`: `invalidate_stacks` callers
- `debug_server/src/server/pause.rs`: `invalidate_stacks` callers
- `debug_server/src/server/watches.rs`: `invalidate_stacks` callers
- `debug_server/src/server/values.rs`: `invalidate_stacks` callers
- `debug_server/src/server/eval.rs`: `call_with_locals`, `hide_tries`, `show_tries`,
  `frame_is_live`, `compile_and_run_expr`
- `debug_server/src/hot_reload.rs`: `apply`
