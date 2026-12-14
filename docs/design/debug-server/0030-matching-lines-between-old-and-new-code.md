# Matching lines and moving breakpoints across a reload

When a hot reload changes a proc, it pairs the lines of the old and new code to move line
breakpoints and keep line numbers right when lines only moved. Raw bytecode words cannot be compared
directly because an edit elsewhere in the proc renumbers jump targets and local slots.

## Reducing and pairing lines

Before comparing, `line_code` reduces each line: locals are compared by name, jump operands are
blanked, and lines from another file are kept as `None`. Three trailing constructs are left out of a
line's code:

- The proc's final `End`, because it belongs to whichever line is last.
- An unconditional jump (`Jmp` or `JmpLoop`) to another line (such as an `if`'s jump over its `else`
  or a loop's jump back) and the rest of the line from it, because it ends a block and belongs to
  whichever statement ends that block, unless the jump starts the line (a line that is only a jump,
  such as `break`, keeps it).
- The `End` that ends a `spawn` block, in the same way.

`kept_lines` pairs the common prefix and suffix first, then finds the longest ordered match of the
lines between them, skipping that ordered match when its table would exceed a size cap. Because an
ordered match keeps only one of two lines that swapped places, a second pass pairs any unpaired line
whose reduced code is unique in both versions, wherever it moved.

## Moving breakpoints

A breakpoint's owner tells the reload whether it sits on the proc's entry or on a line (`Claimant`).
An entry breakpoint stays on the new code's entry. A line breakpoint moves to the matched line and
keeps its instruction (`same_place`) when the code from the line's start up to that instruction is
the same and any jump in the old code goes to where the new code put its old target. Because code
added after a jump to the proc's final `End` can land either inside the jump's block or after it, a
jump to the old final `End` may match either. Otherwise, the breakpoint moves to the line's start.

Breakpoints that land on the same instruction share it, including different breakpoints belonging to
the same client. Only when the same claim (same client and same breakpoint ID) lands on an
instruction twice is the second dropped, with a warning that only the first keeps its condition and
hit count.

## Applies to

- `debug_server/src/hot_reload.rs`: `line_code`, `kept_lines`, `unique_lines`, `named_words`,
  `same_place`, `jump_target`, `Claimant`, `restore_breakpoints`, `keep_claims`
