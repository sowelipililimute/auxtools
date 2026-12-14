# The observer tests force calls through the detour

The checks that observers are cleared (after `Byond::clear_hooks`, in the next world after
shutdown, and after a failed initialization) set all four observers with `arm_left`, then make
calls and check that none ran. A clear that dropped only `OBSERVERS_ARMED` and kept the callbacks
would let unhooked calls skip the trampoline, and those checks would pass without testing the
callbacks. So the probes first call `force_detour`, which queues `run_on_byond_thread` work that
keeps asking to run again. That keeps `QUEUED_WORK` set, which sends every call through the
trampoline whatever `OBSERVERS_ARMED` says, until the probe stops the work.

The sleep watch's current-frame fallback is checked from `do_tests`'s own frame, which entered
before the watch was set, rather than from a frame resumed after `sleep`, because `do_tests` runs
inside `world/New` and has to report before the world reboots.

## Applies to

- `tests/auxtest/src/observers.rs`: `force_detour`, `calls_left_alone`, `arm_left`,
  `test_observers`, `test_observers_last`, `arm_before_failed_init`,
  `auxtest_observers_cleared_by_failed_init`, `auxtest_obs_force_detour`
- `tests/auxtest_host/auxtest_host.dm`: `do_tests`, `auxtest_failed_init`
