# Instruction hooks run from a snapshot of the list

`handle_instruction` iterates over a cloned, immutable snapshot of the hook list
(`Rc<[Rc<dyn InstructionHook>]>`), while `add_hook` and world shutdown replace the snapshot instead
of mutating it. A hook can run DM code that ends the world or installs the next world's hook while
the loop is still running, so keeping a local snapshot prevents anything in use from being freed or
changed underneath it and lets the remaining hooks finish the current instruction.

Holding a `RefCell` borrow across the loop does not work because hooks run DM code whose
instructions dispatch the hooks again, and that nested dispatch must still reach them. Refusing
changes with a `Busy` error instead would leave the ending world's hook installed into the next
world. Cloning the snapshot avoids both problems at the cost of one reference-count increment per
instruction, with no allocation.

## Applies to

- `instruction_hooking/src/lib.rs`: `InstructionHook`, `INSTRUCTION_HOOKS`, `add_hook`,
  `handle_instruction`, `instruction_hooking_shutdown`
- `debug_server/src/lib.rs`: `DebugServerInstructionHook`, `install_server`
