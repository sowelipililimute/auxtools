# Opcode table omissions and stack effects

The instruction table in the bytecode crate defines what the disassembler reads and the assembler
writes. It deliberately omits opcodes that BYOND handles but DreamMaker 516 never emits, and
several included instructions have non-obvious meanings or stack effects.

## Omitted opcodes

| Opcode | Meaning and operands |
| --- | --- |
| `0x06` | old `target << sound(file, repeat)` |
| `0x26` | old `spawn` naming a proc instead of a body (takes an `arg_count` operand) |
| `0x4F` | flips the test flag |
| `0x9C` | does nothing |
| `0x9D` | third entry into `input()` (takes the same three operand words as `Input`) |
| `0xBD` | replaces the value on top of the stack with `null` |
| `0xCE` | `0x26` with `arglist()` |
| `0xD5` | old `target << sound(...)` with 1 to 5 arguments (takes an `arg_count` operand) |
| `0xD6` | old `target << S` for a `/sound` datum |
| `0xD8` | runs as an invalid opcode |

The disassembler fails on any proc containing an omitted opcode (only bytecode DreamMaker 516 does
not produce, such as from much older compilers), and supporting one later requires giving it the
operands above.

## Notable instructions

| Instruction | Meaning |
| --- | --- |
| `WaitforBegin`, `WaitforEnd` | old `waitfor` block statement |
| `IconBlendSimple` | `_dm_icon_blend(icon, other, function)` without x and y |
| `RgbEx` | `rgb()` when the color space is not known to be `COLORSPACE_RGB` at compile time |
| `GradientIndex` | `gradient(Gradient, index)` with the gradient already one value and the index pushed separately |

## Stack effects

- `SetCacheJmpIfNull` pops the value only when it does not jump, whereas `SetCachePopJmpIfNull`
  pops it either way, leaving different stack depths on the jumping path.
- `PushCache` and `PopCache` use a separate stack in the same allocation as the value stack.

## Applies to

- `dmasm/bytecode/src/instructions.rs`: `Instruction` and its opcode list
