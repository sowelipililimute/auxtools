# The raw hook test leaves a hook for the next world to find

Each run of `test_raw_hooks` ends with a raw hook left on `auxtest_raw_left_over`, and the next
world's run checks that shutdown removed it. Without the leftover the check passes without testing
anything. On Linux builds before `516.1664`, where `Proc::hook_raw` is refused, the test installs no
raw hooks and leaves none. Later in the same world, `test_observers_last` calls
`Byond::clear_hooks`, which also removes the leftover, so it installs the leftover again through
`hook_left_over_again`.

`clear_hooks` zeroes `HOOKED_LOW_WORDS` whatever else it does, so after a shutdown a call to a proc
whose hook was not removed skips the trampoline and returns the DM value anyway. The next run
therefore asks `Proc::is_hooked` about the leftover before checking the DM value. The leftover is a
raw hook because a table that survived shutdown whole is already caught when the next
initialization installs the `#[hook]` functions again and gets `AlreadyHooked`. A table that keeps
only its raw entries is caught only by this leftover.

The failed-initialization check works the same way: `fail_init_on_request` calls
`hook_before_failed_init` to install a raw hook right before failing, and `auxtest_failed_init`
checks the DM value and asks the library through `auxtest_raw_cleared_by_failed_init` whether the
proc is still hooked.

## Applies to

- `tests/auxtest/src/raw_hooks.rs`: `test_raw_hooks`, `hook_left_over_again`,
  `hook_before_failed_init`, `auxtest_raw_cleared_by_failed_init`
- `tests/auxtest/src/observers.rs`: `test_observers_last`
- `tests/auxtest/src/lib.rs`: `fail_init_on_request`
- `tests/auxtest_host/auxtest_host.dm`: `auxtest_raw_left_over`, `auxtest_failed_init`
