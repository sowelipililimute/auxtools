# Joining threads and skipping the pipe linger thread under Wine

Under Wine, a process can hang or crash while exiting if one of its threads starts or ends at that
moment. The launcher joins its connection threads before exiting, joins probe workers once they
have answered, and suppresses the pipe linger thread so commands that exit right after talking to a
world finish cleanly.

## Connection and probe threads

- `Client::close` hangs up and joins the client reader thread before returning.
- Dropping a named pipe that was written to starts the `interprocess` crate's linger thread, which
  waits for the other end to read. Hanging up marks the pipe as flushed (`skip_linger`), so no
  linger thread starts, and the world can still read what was sent.
- World-list probe workers are joined when they answer (`Probe::finished_by`). A worker whose world
  does not answer by the deadline is left running at exit, and that world is listed as not
  responding. This limit is accepted because it happens only for an unresponsive world.

## Counting live threads in tests

On Linux, a joined thread can still appear in `/proc/self/task` briefly because the kernel wakes the
joiner before finishing the joined thread's exit. Such a thread has `PF_EXITING` set in its `stat`
flags (the ninth field), so `threads_named` skips those entries. Counting entries alone would report
a joined thread as still running and cause tests that check right after a listing to fail
intermittently.

## Applies to

- `auxtools-cli/src/client.rs`: `Client::close`
- `auxtools-cli/src/local.rs`: `skip_linger`, `Shared::hang_up`, `Probe::finished_by`, and test
  helpers `threads_named` and `released`
