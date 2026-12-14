# `DbgLine` placement from source structure

DreamMaker emits `DbgFile` and `DbgLine` only for worlds built with `#define DEBUG`, placing
`DbgLine` from the source text rather than from compiled code. dmasm reproduces these rules so
breakpoints, stepping, and runtime error line numbers in a reloaded proc match a DreamMaker build.
Placing lines from folded code instead would misplace them wherever a default or condition folds
away.

## Proc start, no-code lines, and read-ahead

- The first debug line in a proc is the first nonempty line after the header. An empty macro
  expansion or a `;` counts as nonempty, and an empty body can take the next proc's header line.
- DreamMaker records a line for every body line, including lines with no code: a variable declared
  without a value (`var/unset`), a `set` statement, and an empty macro only when it is the first
  body line (`RETURN_TYPE(/list)`). A breakpoint on such a line stays on it and stops where the
  next line's code starts. Giving these lines no record in reloaded code would move breakpoints off
  lines present in the built code.
- A lookahead line can precede the last recorded line, such as a condition's final operator before
  its closing parenthesis. The compiler records it anyway and makes the next term record its own
  line.
- For `return "[x]"`, DreamMaker records the read-ahead line and then the `return` statement's own
  line. For a local variable initialized with text starting with an embedded value
  (`var/text = "[n]"`, not static or const), it records the following line before evaluating the
  initializer, so a breakpoint on the next line stops while `text` is still unset. Recording it
  after the initializer would stop at a different place than the built code.
- In a statement whose operator spans lines (`f(a,\n\tb) + 1`), DreamMaker records the operator's
  line before the statement's line.

## Terms, conditions, loops, and assignments

- DreamMaker records the line of a multiline compound term, and of the first term after a variable
  default or a lookahead line. A default that folds away still counts because DreamMaker decides
  from the source.
- Multiline `if` and `while` conditions record their closing parenthesis's line, and the next term
  then records its own line even if the line number is unchanged.
- In `for (k, v in L)`, the value variable is declared after reading into the body, so DreamMaker
  records the body's line and then the loop's line again.
- The place of `-=` and similar operators gets no debug line of its own, whereas `=` to a list
  element does.

## Applies to

- `dmasm/compiler/src/compiler.rs`: line handling at the start of `Compiler::emit_expr`
- `dmasm/compiler/src/compiler/statements.rs`: proc start, lookahead cases in `emit_statement`,
  `condition_end`, the `ForKeyValue` arm, the assignment place, `emit_block_inner`,
  `text_read_ahead`, `after_leading_text`
