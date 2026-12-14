# Testing worlds built without `DEBUG` for loops jumping to offset 0

Without `DEBUG`, a proc has no `DbgFile` or `DbgLine` records, so a loop at its start jumps back to
offset `0`. With `DEBUG`, the leading debug records make the loop jump to a later offset instead.

`debug_test_plain.dme` includes `debug_test_host.dm` and deliberately omits `#define DEBUG`. Adding
`#define DEBUG` to match the other `.dme` silently drops the only coverage of a jump to offset `0`
(for the offset `0` rule, see
[identifying frames by proc instance ID](../debug-server/0001-identify-frames-by-proc-instance-id.md)).

## Applies to

- `tests/debug_test_host/debug_test_plain.dme`
- `tests/debug_test/src/main.rs`: plain-world checks
