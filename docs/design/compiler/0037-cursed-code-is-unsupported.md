# Refusing cursed DM code as unsupported

dmasm may treat "cursed" DM code as unsupported: code that no competent DM programmer writes
deliberately and that compiles only through quirks in DreamMaker's grammar or code generation (such
as `catch(L[1])`, `for (l[1] = 1 to 3)`, `()` as an omitted expression, or whitespace next to `.` or
`:`). The one hard rule is that dmasm must never silently compile such code into code that behaves
differently from DreamMaker's. For cursed code, dmasm may refuse it as unsupported, accept it with a
warning, or reproduce DreamMaker's behavior.

Refusals return `CompileError::UnsupportedStatement` with `Id::UnsupportedStatement` (see
[stable IDs for compiler diagnostics](0035-diagnostics-have-stable-ids.md)). Each message starts
with `unsupported: ` followed by text kept in a `const` next to the check: the refused form with an
example, a colon, and what DreamMaker does with it. Hot reload keeps the proc as the running world
has it until a rebuild, `auxtools check` reports the error, and the comparison tool reports it as a
compile error. Each refusal is recorded as a deliberate limit in the design note covering the form
rather than as a GitHub issue, and has a unit test. The DreamMaker comparison worlds keep no cases
for refused forms, and `// Known:` entries are only for bytecode differences that behave the same.

Where DreamMaker's parse differs from SpacemanDMM's, the parser can only reject the form. The one
parser rejection of this kind is a conditional missing its else arm at the end of a statement
(`x = a ? 1 :` at the end of a line), where DreamMaker reads the next line as the else arm.
Elsewhere, the parser accepts cursed forms because dreamchecker and the language server use the same
parser, and dmasm refuses them. The parser is also lenient where DreamMaker's rules are irregular.
It accepts every line break inside a string's embedded expression at any indentation, and keeps line
breaks in macro arguments that DreamMaker refuses, while still joining the ones DreamMaker joins
(directly after a macro call's `(` or an argument's `,`), so nothing DreamMaker builds is refused.

For any code, cursed or not, dmasm may accept code that DreamMaker refuses, warning with an ID of
its own when the condition is easy to detect (for example, `ScopeOnUntypedVariable` for `u::x` on an
untyped `u`, `WriteThroughTypeScope`, `SafeWriteToConstant`, `LocalConstNotConstant`,
`UndefinedDeclaredType`, `CallerOrCalleeBefore516`, `TextEmbedWithoutArgument`, and
`AssignmentToDereferencedCall`). These are not BYOND bugs, so they do not use `Byond` IDs and do not
appear in `byond_bugs`.

Refusals are recorded in the notes covering each form:

- [Later `static` and `const` locals](0036-refusing-undefined-variables-and-fields.md)
- [Loop variables, range loop steps, and key-value values](0024-for-list-loops.md)
- [`catch` parameters, `del`, and `input()` with two `in` lists](0026-statement-details-copied-from-dreammaker.md)
- [`:=` through dereferenced or scoped safe chains](0003-safe-navigation-chains.md)
- [`&`, `initial()`, and `issaved()` of a dereference before 516.1668, `*(-p)++`, and value-used assignments to dereferenced unary safe chains](0028-pointers.md)
- [Typed `:` lookups and worlds that reparent engine types](0006-chain-lookup-of-vars-and-procs.md)
- [Text macros followed by a digit](0019-text-macros.md)

## Applies to

- `dmasm/compiler/src/compiler.rs`: `CompileError::UnsupportedStatement`
- `dmasm/compiler/src/diagnostic.rs`: `Id::UnsupportedStatement`, `ScopeOnUntypedVariable`,
  `WriteThroughTypeScope`, `SafeWriteToConstant`, `LocalConstNotConstant`, `UndefinedDeclaredType`,
  `CallerOrCalleeBefore516`, `TextEmbedWithoutArgument`, `AssignmentToDereferencedCall`
