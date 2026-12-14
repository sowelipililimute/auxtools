# Polling until a paused world resumes after debugging clients leave

When a test expects a paused world to resume after its last debugging client disconnects, it polls
for a while instead of checking once.

Every new connection counts as a debugging client until it sends `Watcher` (see
[pauses with several clients](../cli/0007-pauses-with-several-clients.md)), so a command from
another process, such as another suite's `auxtools list` probing every world, briefly keeps the
world paused between connecting and sending `Watcher`. A single check fails whenever such a
connection happens to be open.

## Applies to

- `tests/debug_test/src/main.rs`: `expect_carries_on`
- `tests/launcher_test/src/main.rs`: `carries_on`
