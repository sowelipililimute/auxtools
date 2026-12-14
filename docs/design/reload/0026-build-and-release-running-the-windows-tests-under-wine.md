# Running Windows tests under Wine

Running the Windows test binaries under Wine on Linux hits two Wine quirks that `ci/run-tests.sh`
works around: panicking binaries exiting with status `0`, and headless window creation failing
without a graphics driver.

- **Panics exiting with status `0`:** A Rust binary that panics under Wine can exit with status `0`,
  so `ci/run-tests.sh` fails a status-`0` run if its log contains a panic line
  (`thread '...' panicked at`) at the start of a line. Because a world's own output is indented in
  the log, panics from the world do not trigger this check. Keep world output indented so that
  distinction holds.
- **Headless graphics driver:** Without a display, Wine has no graphics driver and can refuse to
  create a window, causing `dd.exe` to exit with code `1` before logging in. Wine's `null` driver
  accepts every window, but the setting is prefix-wide (preventing other programs in that prefix
  from opening windows) and an already open desktop keeps the driver it started with. When
  `WINEPREFIX` is unset, `ci/run-tests.sh` configures the `null` driver in its own prefix and waits
  for `wineserver` to exit so the setting takes effect. Because the setting is prefix-wide, the
  script never modifies a caller-supplied `WINEPREFIX`.
- **Prefix creation and the test service:** The registry query that checks the graphics driver runs
  once before the parallel tests so the prefix is created once rather than simultaneously by every
  test. The test service's Wine image pins WineHQ 11.0 on Debian trixie and gives each test a copy
  of a prefix created when the container starts, so `WINEPREFIX` is supplied there and
  `ci/run-tests.sh` leaves it untouched.

## Applies to

- `ci/run-tests.sh`
