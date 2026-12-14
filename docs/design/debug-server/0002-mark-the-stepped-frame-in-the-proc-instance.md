# Marking the stepped frame in its proc instance

Stepping marks the stepped frame by writing a 16-bit value into the proc instance field auxtools
calls `mega_hack`. BYOND does not initialize this field and reuses proc instance memory, so a new
call can start with a stale mark from an earlier step. In addition, `spawn(-1)` runs its block in a
new execution context above the current one, carrying a copy of the same proc instance with the same
mark.

- Each mark is new and never 0 (the value a cleared field holds), handed out by a wrapping
  process-wide counter (`LAST_MARK`). It is process-wide rather than per debug server because marks
  outlive the server that wrote them, and every world load (including an in-place reboot) creates a
  new server. A per-server counter restarting from its first value could reuse a mark still carried
  by a long-sleeping proc instance from the previous server, so the step would never end and the
  debugger would pause later in an unrelated proc.
- While a step is active, `mega_hack` is cleared at the start of every new call (`starts_call`, see
  [identifying frames by BYOND proc instance ID](0001-identify-frames-by-proc-instance-id.md)) so a
  reused proc instance cannot carry the active mark.
- A context is the stepped frame only if its proc instance has the mark and no parent context has
  the same mark. A marked context with the mark below it is a `spawn(-1)` copy, so Step Over skips
  it instead of stopping inside the `spawn(-1)` block.

## Applies to

- `debug_server/src/instruction_hooking.rs`: `ProcInstanceRef::new`, `LAST_MARK`, `is`, `is_frame`,
  `is_copy`, `forget_copy`, `Stepper::starts_call`, step handling in `Server::handle_instruction`
