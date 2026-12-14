# DAP and VS Code display rules

The debug adapter adjusts stack traces, variable lists, disassembly responses, and data breakpoint
responses to satisfy four DAP and VS Code UI rules:

- **Frame columns and the exception widget:** VS Code displays the exception widget for a stopped
  frame only when the frame's column is greater than 0. The adapter assigns column `1` to the top
  stack frame and column `0` to every other frame so the widget appears on the frame that stopped.
- **Unique variable names:** Within a single DAP variables container, VS Code merges or hides
  entries that share a name, even though DM objects can hold multiple entries with the same name.
  The adapter appends ` #N` to repeated names, where `N` counts earlier entries with that name, so
  the second `x` appears as `x #1` and the third as `x #2`.
- **Exact disassembly counts:** A DAP disassemble response must contain exactly the number of
  instructions requested. When the requested range extends outside the proc's code, the adapter
  returns invalid instructions for those addresses instead of omitting them.
- **Refused data breakpoint targets:** When a `dataBreakpointInfo` response omits `dataId`, VS Code
  hides **Break on Value Change** for that variable and never displays the response's `description`,
  so the user never sees why the variable cannot have a data breakpoint. The adapter therefore
  returns a `dataId` for every `dataBreakpointInfo` request. When a target is refused (because
  debugging is disabled, the world is not connected, or the debug server refuses it), the adapter
  records that `dataId` with its refusal reason. Choosing **Break on Value Change** then creates an
  unverified data breakpoint carrying that reason as its message and prints the reason in the Debug
  Console.

## Applies to

- `auxtools-cli/src/adapter.rs`: `stack_trace`, `variables`, `disassemble`
- `auxtools-cli/src/adapter/data.rs`: `data_breakpoint_info`, `unwatched`, `set_data_breakpoints`
