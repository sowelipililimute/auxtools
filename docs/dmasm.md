# dmasm

dmasm assembles, disassembles, and compiles BYOND's DM bytecode. auxtools uses it to evaluate
expressions in the debugger, show a proc's instructions, and hot-reload source changes into a
running world.

## Crates

dmasm is split into three crates:

- `dmasm-bytecode` (`dmasm/bytecode/`) converts a proc's bytecode to named instructions and assembles
  instructions back into bytecode. It requires no parser. The
  [DM bytecode specification](dmasm-specification.md) lists every instruction.
- `dmasm-compiler` (`dmasm/compiler/`) compiles procs, proc bodies, and expressions parsed by
  SpacemanDMM's `dreammaker` crate. It emits the same instructions as DreamMaker for a target BYOND
  build and warns about known BYOND bugs. The [proc compiler reference](dmasm-compiler.md) covers
  supported constructs, validation against DreamMaker, and known differences.
- `dmasm-reload` (`dmasm/reload/`) diffs two parses of a codebase and uses `dmasm-compiler` to
  compute the proc, variable, type, and resource updates for a running world, flagging any edits
  that require a reboot or a rebuild.

The `dmasm` crate re-exports all three crates, exposing the bytecode types, `assembler`, and
`disassembler` at its root alongside the `compiler`, `reload`, and `diagnostic` modules.

Every error, warning, reload refusal, and reload note carries an ID from `diagnostic::Id`. Match on
the ID in code rather than the message text, which is written for human readers and may change.

Each crate provides a `serde` feature that derives serde's traits for its types. Enabling `serde` on
`dmasm` enables it across all three crates.

## Supported builds

dmasm supports BYOND builds 515.1637–516.1689. Select the target build with `ByondVersion`.

## License

dmasm is licensed under GPL-3.0. See [dmasm/LICENSE](../dmasm/LICENSE).
