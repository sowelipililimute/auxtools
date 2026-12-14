# Instruction addresses and instruction breakpoints

DAP names instructions by string memory references and resends the full list of instruction
breakpoints on every change, while hot reload replaces a proc's bytecode and keeps old code alive
for sleeping procs until reboot. auxtools packs each instruction's location into an 80-bit
`InstructionAddress` (`u128`, formatted as `0x` followed by 20 uppercase hexadecimal digits) so
instruction breakpoints survive reloads (for frame IDs, see
[identifying frames by BYOND proc instance ID](../debug-server/0001-identify-frames-by-proc-instance-id.md)).

## Instruction addresses

An instruction address packs the proc ID (bits 79–48), code ID (bits 47–16), and instruction
offset (bits 15–0) into `InstructionAddress` (`u128`), capped at `MAX_INSTRUCTION_ADDRESS`.
Offsets count 4-byte words, both here and in profiler records. DAP memory references and
instruction pointer references use this encoding, and signed DAP `offset` displacements wrap within
the 80-bit address space (`shift_address`).

Code ID `CURRENT_CODE` is the proc's current code, while non-zero IDs up to `MAX_OLD_CODE` refer to
older versions kept until reboot, so their addresses remain valid only until the world reboots. Old
code IDs are never recycled because clients, stack frames, and profiler totals may still hold an
older ID until reboot, and reusing it could silently name different code. `UNNUMBERED` represents old
code that ran after all numbered IDs were used, and no request can name it.

A hot reload never changes a proc's ID, so only the code ID and offset of an address can change.

## Instruction breakpoints

- An instruction breakpoint is accepted only at the start of an instruction, because placing one
  inside an instruction would overwrite operands.
- Because the proc ID never changes, the debug adapter finds where a reload left a breakpoint by
  keeping the originally requested address and replacing its low 16 bits with the claim's current
  offset (`address_with_offset`).
- On a DAP resend, an incoming entry matches an existing breakpoint when it asks for either the same
  address or the address a reload moved that breakpoint to. Because one breakpoint's moved address
  can equal another's requested address, the list is paired twice (requested first then moved, and
  the reverse). The pairing with more matches wins, with ties broken in favor of requested-first. A
  matched breakpoint keeps its ID and therefore its hit count (see
  [breakpoints as separate, client-owned instruction claims](0008-breakpoints-are-separate-claims-owned-by-a-client.md)).
- A breakpoint whose code a reload removed stays unverified.

## Applies to

- `auxtools-protocol/src/messages.rs`: `InstructionAddress`, `CURRENT_CODE`, `UNNUMBERED`,
  `MAX_OLD_CODE`, `MAX_INSTRUCTION_ADDRESS`, `CodeRef`, `address`, `from_address`,
  `address_with_offset`, `shift_address`
- `auxtools-cli/src/adapter.rs`: `live_address`, `set_instruction_breakpoints`,
  `apply_instruction_breakpoints`, `address_text`, `parse_address`, `instruction_window`
- `auxtools-cli/src/profile.rs`: `stop`
- `debug_server/src/server/code.rs`: `OldCodes`, `Codes::old_code_number`, `Codes::old_code`
