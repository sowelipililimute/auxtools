# The Windows crash handler must not wait or panic

On Windows, the debugger installs an unhandled exception filter that prints a crash report and
reports the exception to clients as a runtime stop (`"native exception"`). It returns
`EXCEPTION_EXECUTE_HANDLER` so the process takes the exit the exception leads to.

The report runs inside `auxtools::catch_panic`, because a panic escaping the filter would abort the
process instead. After a native exception, the DM frame may be corrupt and reading it can fault
again, so the report prints the native exception first and reads the DM context last.

Because the filter runs on the faulting thread, that thread may already hold the code index lock or
the journal's frame cache lock. Both are taken with `try_lock`: `index` returns `None` so callers
read code uncached, and `journal_stack` skips its cache.

## Applies to

- `debug_server/src/crash_handler_windows.rs`: `exception_filter`, `report`
- `debug_server/src/code_index.rs`: `index`
- `debug_server/src/server/journaling.rs`: `journal_stack`
