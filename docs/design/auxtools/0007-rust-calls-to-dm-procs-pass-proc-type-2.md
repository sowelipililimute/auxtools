# Passing proc type `2` when calling DM procs from Rust

BYOND's own direct proc calls pass proc type `2` to `call_proc_by_id` and `call_datum_proc_by_name`.
Passing `0` makes `..()` misbehave in a proc that has no parent, so `Proc::call` and `Value::call`
pass `2`.

## Applies to

- `auxtools/src/proc.rs`: `Proc::call`
- `auxtools/src/value.rs`: `Value::call`
