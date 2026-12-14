# Synchronizing rewrites to the opcode jump table

Any thread may call `hear_all` so the instruction handler sees the next instruction when work is
pending, while BYOND's thread calls `hear_only` and reads the jump table on every instruction.

- Jump-table entries are atomics rewritten only while holding `LISTENING`, which makes `Table` safe
  to share between threads.
- The naked stubs read `ORIGINAL_TABLE`, `DISPATCH_START`, `PASS`, and `UNKNOWN_NEXT` by symbol, and
  the table stubs also clear `PASS`. Because those accesses are invisible to Rust, those statics
  cannot sit behind a lock. Together with `UNKNOWN_ORIGINAL` and `PASS_UNKNOWN`, they are
  `static mut` and only BYOND's thread writes them once the table is installed.
- `hear_all` sets `ALL = true` only after every entry points at the handler stub, because callers
  return early when `ALL` is set and rely on every opcode already reaching the handler.

After calling `hear_only`, the caller must check pending work again because another thread may have
called `hear_all` in the meantime.

## Applies to

- `auxtools/src/instruction_hook.rs`: `Table`, `LISTENING`, `ALL`, `hear_all`, `hear_only`,
  `ORIGINAL_TABLE`, `DISPATCH_START`, `UNKNOWN_ORIGINAL`, `UNKNOWN_NEXT`, `PASS`, `PASS_UNKNOWN`
