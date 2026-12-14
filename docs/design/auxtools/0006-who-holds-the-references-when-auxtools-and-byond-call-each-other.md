# Reference ownership across auxtools and BYOND calls

BYOND and auxtools transfer value references differently depending on which side initiates the call
and which hook path runs.

- **Detour arguments, `src`, and `usr`:** In the `call_proc_by_id` detour, the callee owns the
  argument references, so `call_proc_by_id_hook` takes them over (`Value::from_raw_owned`) to
  release them when the hook finishes. BYOND keeps its references to `src` and `usr`, so the hook
  acquires new ones (`Value::from_raw_borrowed`). When BYOND refuses the new reference (after
  `auxtools_full_shutdown` or when BYOND raises a runtime error), `Value::from_raw_borrowed` (and
  therefore `Clone` for `Value`) returns `null` instead of a `Value` that would later release a
  reference it never acquired.
- **Raw hook arguments:** A raw hook that handles the call releases each argument once itself, and
  `call_proc_by_id_hook` releases nothing. When the hook declines, nothing is released, because
  BYOND's original `call_proc_by_id` then consumes the arguments (see
  [raw proc hooks](0026-raw-proc-hooks.md)).
- **Detour return value:** BYOND takes over the reference carried by the detour's return value, so
  the detour forgets its `Value` instead of dropping it.
- **Frame values in `proc_starting`:** The running frame keeps its references to `src`, `usr`, and
  the arguments, so `Value` instances made from them acquire new references
  (`Value::from_raw_borrowed`).
- **Frame `.` in `proc_starting`:** A frame's `.` is `null` when a proc starts, so `proc_starting`
  moves the hook result's reference into `.` without releasing an old value. Writing `.` this way
  anywhere other than at a proc's start would leak the previous value.
- **Calls from auxtools to BYOND:** `call_proc_by_id` and `call_datum_proc_by_name` consume one
  reference per argument. `Proc::call` and `Value::call` convert the arguments into `Value`s
  (`IntoArgs`), each owning one reference, and hand those references to BYOND by forgetting the
  `Value`s without dropping them. The result comes back owning a reference (`Value::from_raw_owned`).

## Applies to

- `auxtools/src/hooks.rs`: `call_proc_by_id_hook`, `proc_starting`
- `auxtools/src/proc.rs`: `Proc::call`
- `auxtools/src/value.rs`: `Value::call`, `Value::from_raw_borrowed`, `Value::from_raw_owned`
