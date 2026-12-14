# Resolving breakpoint lines under hot reload

Under hot reload, a breakpoint line from an editor can refer to the unsaved buffer, the saved file
on disk, or the code currently running in the world.

DAP has no standard way to report unsaved edits, though after a save VS Code resends a file's
breakpoints with `sourceModified` set to mean the saved file. Unsaved state counts only while hot
reload is active, under three rules:

- The VS Code extension sends a custom `auxtoolsUnsaved` request with the file's path and whether
  it has unsaved changes.
- A client that never sends `auxtoolsUnsaved` is never treated as having unsaved text.
- `sourceModified` always means the file on disk, even if the file is still marked unsaved.

With hot reload off, breakpoints apply to the running code at once and nothing is deferred. While a
file has edits the world does not run yet, its breakpoints already in the world stay in place and
the new lines are held and applied after the reload. An empty breakpoint list is the sole
exception, removing the file's breakpoints at once.

Once a reload is applied, the adapter updates breakpoints to the reloaded text before handling the
next request. Otherwise, a save notification arriving next would compare against stale world text
and treat the world as behind its file.

## Applies to

- `auxtools-cli/src/adapter.rs`: `UnsavedArguments`, `unsaved_changed`, `set_breakpoints`,
  `code_changed`, and the `code::Event::Reload` arm of `code_event`
