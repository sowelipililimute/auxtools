# Stable IDs for compiler diagnostics

Every compile error, warning, BYOND bug, and hot reload refusal carries a stable `Id`. Callers (the
debugger, CLI, and hot reload) decide by the ID rather than the message, so messages can be
reworded freely. Renaming or removing an `Id` is a breaking change for callers.

Each `Diagnostic` also carries structured fields so callers never parse message text:

- `Span::file` is relative to the `.dme`'s directory, or `None` for code compiled from text (such
  as debugger expressions), where the caller supplies the file name. `Span::column` counts from 1.
- Values a caller needs from a diagnostic are carried as typed data in `Detail`.

Hot reload plans do not carry compile warnings: `ProcReload::warnings` is skipped when a plan is
serialized. The launcher that compiled the plan reports them, and the world never reads them.
Because postcard encodes enum variants by index, sending warnings would put every `Id` on the wire
and turn every new ID into a protocol change.

## Applies to

- `dmasm/compiler/src/diagnostic.rs`: `Id`, `Diagnostic`, `Span`, `Detail`
- `dmasm/reload/src/reload.rs`: `ProcReload`
