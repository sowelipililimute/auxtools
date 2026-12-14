# Binary compatibility with Ubuntu 22.04 and Windows 10

Released launcher and debug library binaries must run on the older systems BYOND servers use, with
Ubuntu 22.04 and Windows 10 as the compatibility floors.

Linux binaries are built on Ubuntu 22.04 because building on a newer system links against newer
glibc and libstdc++. The test service's Linux image runs Ubuntu 22.04, so a dependency on a newer
system library also shows up as a test failure. On Windows, the C runtime is linked statically and
binaries may import only system DLLs present on Windows 10, so any import from a redistributable DLL
indicates a misconfigured build. The `test-windows` job runs on `windows-2022` because Windows
Server 2022 is of the Windows 10 generation.

`ci/check-linux.sh` and `ci/check-windows.sh` enforce these floors on every released file by
checking the architecture, the newest required glibc/`GLIBCXX` or Windows version, and the imported
library allowlist. Any new shared-library dependency fails these checks until it is confirmed to
exist on the oldest supported operating system and added to the allowlist.

`user32.dll` is on the Windows allowlist because crossterm, which the REPL's line editor and text UI
use, calls `GetForegroundWindow`, `GetKeyboardLayout`, and `ToUnicodeEx` to translate key presses.
BYOND's `dd.exe`, `dreamdaemon.exe`, and `byondcore.dll` all import it too (checked on BYOND
516.1689), so every system that runs a world has it.

## Applies to

- `.github/workflows/ci.yml`: `build-linux` and `test-windows` jobs
- `ci/check-linux.sh`
- `ci/check-windows.sh`
