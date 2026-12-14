# Test time limits derived from Wine measurements

Test time limits are sized from waits measured under Wine, the slowest place the suites run (often
several at once), letting a slow but working world pass while still failing a dead world soon.

Under Wine with five suites running at once, the longest measured wait for a DAP response or event
was 1.2 s (`test_support::dap::TIMEOUT`), and a debug server request takes about a second (`TIMEOUT`
in `test_support::debug`). About one `dd.exe` start in 500 under Wine had not connected after 15 s
(`test_support::dap::START_TIMEOUT`, while `START_TIMEOUT` in `test_support::debug` has no recorded
measurement), so lowering the start limits brings back rare start failures under Wine.

`test_support::cli::TIMEOUT` bounds waits on a `Background` command (`line_with`, `error_with`,
`finish_apart`) and must stay above the `--timeout` tests give background commands, so a command
that times out reports what it waited for before the helper gives up. `COMMAND_LIMIT` bounds a
command run to completion (`ran`) and must not be lower than any command's own limit, including the
`--timeout` values tests pass to `run`. A command still running at `COMMAND_LIMIT` is stopped, and
the check fails with the command and what it printed.

## Applies to

- `tests/support/src/dap.rs`: `TIMEOUT`, `START_TIMEOUT`
- `tests/support/src/debug.rs`: `TIMEOUT`, `START_TIMEOUT`
- `tests/support/src/cli.rs`: `TIMEOUT`, `COMMAND_LIMIT`, `Background`, `ran`
