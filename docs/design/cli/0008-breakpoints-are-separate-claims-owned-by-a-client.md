# Breakpoint claims, hit conditions, and failing conditions

Several clients can set breakpoints in one world, one client can put several on one instruction with
different conditions, hot reload moves breakpoints, and editors resend a file's whole list on every
change. Each breakpoint is therefore an independent claim owned by one client.

## Claims and cleanup

Each breakpoint is separate, even from the same client's other breakpoints at the same instruction.
Condition, hit condition, hit count, and condition-error count belong to that breakpoint, so clients
never see each other's. The client chooses breakpoint IDs, and a `BreakpointSet` with an ID the
client already uses silently replaces that breakpoint, even at another location.

With `exact`, the breakpoint goes on the exact instruction. Without `exact`, offset `0` means the
proc's entry: the server moves it to the entry offset, and hot reload keeps it at the entry of the
new code, while other offsets are used as given. `BreakpointTrigger` replaces condition, hit
condition, and log message at the breakpoint's current location (which hot reload may have moved),
and a new condition or hit condition resets the hit count. `BreakpointUnset` returns how many hits
were skipped because the condition failed.

On disconnect, the world removes that client's breakpoints and releases a pause held only by it.
When the last client disconnects, the world also removes every instruction hook
(`Breakpoints::clear`, `unhook_all`) and stops any step. This is a separate sweep, not just the sum
of per-client cleanup.

## Hit conditions and failing conditions

Hit conditions count from 1, a bare `N` means the `N`th hit and every later one (`>= N`), and a
single `=` is accepted as `==`. When a condition fails at run time (for example, on a `null`
reference), that hit is skipped with no pause and no log, the owning client is told once
(`ConditionFailed`) so repeated failures do not flood it, and skipped hits are counted for
`BreakpointUnset`. The same rule applies to data breakpoints. Sending a different condition with
`BreakpointTrigger` or `WatchTrigger` re-arms the report, whereas resending the same condition does
not.

## Client handling

A client sends `Disconnect` only to a world that sent a hello, because worlds without a hello
predate that request. When an editor resends a file's list, breakpoints the debug adapter already
tracks keep their claim and hit count, and a changed condition or hit condition goes as
`BreakpointTrigger` to update the claim where reload moved it rather than at the source line.
`trace` relies on disconnect cleanup if it fails partway, but on normal exit it unsets its
breakpoints before disconnecting to collect each one's condition-error count, because disconnecting
first would drop them without the counts.

## Applies to

- `auxtools-protocol/src/messages.rs`: `Request::BreakpointSet`, `Request::BreakpointTrigger`,
  `Request::BreakpointUnset`, `HitCondition::parse`, `HitCondition::takes`,
  `Response::ConditionFailed`
- `debug_server/src/server/breakpoints.rs`: `Claim`, `Claimant`, `handle_breakpoint_set`,
  `handle_breakpoint_trigger`, `handle_breakpoint_unset`, `breakpoint_offset`, `forget_client`,
  `condition_failed`, `Breakpoints::clear`
- `debug_server/src/instruction_hooking.rs`: `unhook_all`
- `debug_server/src/server/watches.rs`: `watch_trigger`
- `debug_server/src/server/sessions.rs`: `remove_client`
- `auxtools-cli/src/client.rs`: `Client::leave`
- `auxtools-cli/src/adapter.rs`: `apply_breakpoints`
- `auxtools-cli/src/cli/trace.rs`: `trace`
