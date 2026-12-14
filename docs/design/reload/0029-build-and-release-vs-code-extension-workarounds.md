# VS Code extension compatibility workarounds

The packaged VS Code extension works around behaviors of VS Code, companion extensions, and DM
syntax when launching the debug adapter, resolving configurations, and finding hover expressions.

- **Executable bit on Linux:** Packaging can drop executable permissions on Linux, so
  `ensureExecutable` makes the launcher executable before running it.
- **Missing `launch.json`:** When no `launch.json` exists, VS Code calls `resolveDebugConfiguration`
  with an empty configuration containing no `type`, `request`, or `name`. The extension treats that
  as the no-`launch.json` case and prompts for a world file.
- **DreamMaker language client paths:** The DreamMaker language client resolves `CurrentDME` and
  `CurrentDMB` only inside its own debugger, so the extension's configurations call its
  `dreammaker.getFilenameDme` and `dreammaker.getFilenameDmb` commands instead.
- **Combined `-D` define flags:** After variable substitution, the SS13 Build Flags extension's
  command returns several `-D` flags in one string, so a `defines` entry starting with `-D` is split
  into separate defines and empty entries are dropped.
- **Global hover expressions:** In DM, `::name` reads the global variable even when a local shares
  the same name, so `expressionAt` preserves a leading `::`.
- **Ternary and member `:`:** DreamMaker 516.1689 tells a ternary separator `:` from member access
  `:` by what comes directly before the colon. Whitespace or the start of the line always makes it a
  ternary separator. A name directly before it always makes it member access, even in a ternary's
  middle operand (`a ? b:c : d` reads `b:c`, while `a ? b:c` fails to compile with "expected ':'").
  After `)`, `]`, a number or string literal, or a name directly after `::`, it is a separator when
  a ternary `?` is open and member access otherwise (`a ? l[1]:c` separates, while `z ? b : l[1]:c`
  reads `l[1]:c`). The `?` of `?.`, `?[`, and `?:` opens no ternary, and `?:` is always member
  access. The hover search (`separates` and `ternaryOpenAt`) applies this rule on the current line
  only.

## Applies to

- `editors/vscode/extension.js`: `ensureExecutable`,
  `ConfigurationProvider.provideDebugConfigurations`, `resolveDebugConfiguration`,
  `resolveDebugConfigurationWithSubstitutedVariables`
- `editors/vscode/buildflags.js`: `cliDefines`
- `editors/vscode/expression.js`: `expressionAt`, `separates`, `ternaryOpenAt`
