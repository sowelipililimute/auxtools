# Running proc hooks and per-call work without holding locks

Proc hooks and `run_on_byond_thread` work can call DM procs (re-entering the proc-call path), register
hooks, and queue more work.

- `call_proc_by_id_hook` and `proc_starting` clone the hook's entry and drop the `PROC_HOOKS`
  `RefCell` borrow before running it, because holding it would panic if the hook installs or
  removes a hook, including removing itself.
- `on_proc_call` drains `PROC_CALL_WORK` and releases the mutex before running the work, because
  holding it would deadlock if work calls a DM proc.
- `PROC_CALL_WORK_PENDING` holds two bits: `QUEUED_WORK` for queued work and `OBSERVERS_ARMED` for
  the [every-call observers](0033-every-call-observers.md). `run_on_byond_thread` sets
  `QUEUED_WORK` while it holds the `PROC_CALL_WORK` lock. After putting back work that asked to run
  again, `on_proc_call` clears `QUEUED_WORK` only if the queue is empty and sets it otherwise, both
  under the lock. Setting it again matters because work that calls a DM proc re-enters
  `on_proc_call`, which can find the queue empty (the outer call took it) and clear the bit just
  before the outer call puts the work back. `drop_queued_work` clears `QUEUED_WORK` while it still
  holds the lock, so work another thread queues right after keeps its bit.
- `on_proc_call` increments `PROC_CALLS` with a relaxed load and a relaxed store instead of an
  atomic read-modify-write, because only BYOND's thread writes it while other threads only read it.

## Applies to

- `auxtools/src/hooks.rs`: `call_proc_by_id_hook`, `proc_starting`
- `auxtools/src/lib.rs`: `on_proc_call`, `run_on_byond_thread`, `drop_queued_work`,
  `PROC_CALL_WORK`, `PROC_CALL_WORK_PENDING`, `QUEUED_WORK`, `PROC_CALLS`, `proc_calls`
