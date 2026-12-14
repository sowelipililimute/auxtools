# A breakpoint opcode never reaches BYOND

A breakpoint replaces an instruction's words with debugger-only opcodes and stores the original
words by address in `ORIGINAL_BYTECODE`. BYOND does not recognize these opcodes and ends a proc with
a bad-instruction error if it executes one. Because DM code can still run after `world/Del` while
the debugger shuts down, no path may ever let BYOND execute a breakpoint opcode.

- On a breakpoint, the hook copies the original instruction back before BYOND runs it and adds the
  address to the stepper's `stepped_over` list, and the next hook call (in any frame) re-arms them.
  A list lets several addresses wait at once (such as when an evaluation during a pause steps over
  another breakpoint) without re-arming an earlier one early to make room. Tracking them per frame
  would fail: a call made by the stepped-over instruction would run without the breakpoint and miss
  it on recursion, and a frame that returns, throws, sleeps, or is terminated there would leave the
  breakpoint disarmed (permanently if the frame ends, or until it runs again if it sleeps).
- After any pause handled earlier in the same hook call, the hook reads the opcode again because the
  pause may have set a breakpoint on the instruction about to run.
- Any path that stops the instruction hook must remove all breakpoints first, including shutdown
  (`instruction_hooking_shutdown`) and giving up after repeated panics (see
  [stopping panics and world shutdowns at `guard`](0016-panics-and-world-ends-stop-at-guard.md)).
  `ORIGINAL_BYTECODE` is a static rather than server state because `unhook_all` removes breakpoints
  from paths with no server: shutdown, and a give-up decided while the server is held.
- The hook's fast path (`passes`) must never pass an instruction while `stepped_over` is non-empty,
  or those breakpoints would never be re-armed. Because `unhook_all` cannot reach the server's
  `stepped_over` list, `Stepper::stop` must also empty it whenever all breakpoints are removed while
  a server exists: when the last client disconnects (`remove_client`) and on give-up (`give_up` in
  `lib.rs`). Without that, a list left after a panic would keep `passes` from passing for the rest
  of the world.

## Applies to

- `debug_server/src/instruction_hooking.rs`: `OPCODE_DEBUG_BREAK`, `OPCODE_DEBUG_OPERAND`,
  `ORIGINAL_BYTECODE`, `arm`, `Stepper::stepped_over`, `Stepper::step_over_breakpoint`,
  `Stepper::rearm_stepped_over`, `Stepper::stop`, `hook_instruction`, `unhook_all`,
  `instruction_hooking_shutdown`, `passes`, `Server::handle_instruction`
- `debug_server/src/server/sessions.rs`: `remove_client`
- `debug_server/src/lib.rs`: `settle`, `give_up`
