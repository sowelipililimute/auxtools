# Resolving duplicate local variables from validated source scopes

BYOND's proc local table records only ordinary local variable names in slot order, with no lexical
block boundaries in bytecode. Ranking slots solely by their bytecode operand ranges misidentifies
same-named locals after a variable's last use inside its block, across loop back-edges, or when a
sibling local has no initializer or operand yet.

`dmasm-reload` extracts ordinary local declarations, lexical block parents and statement ranges, and
statement file and line spans in compiler order alongside the separate `static` and `const` walker
(see [matching `static` and `const` locals by enclosing blocks](../reload/0016-static-and-const-locals-are-matched-by-their-blocks.md)).
The walker mirrors compiler constant folding for `if` and `while` conditions so dead branches do not
shift slot indices, and extends statement spans with SpacemanDMM's closing-parenthesis `end_lines`
so multiline conditions and calls match the compiler's `DbgLine` markers. `SourceGlobals` carries
this metadata only for procs with repeated ordinary local names, sending the proc's complete
ordinary declaration list so the debug server can verify full slot alignment.

The debug server pins source scopes per `(ProcId, bytecode_ptr)` alongside local name records and
binds each entry lazily against `Code::read` through `code_index::exact_running`. A pending binding
requires the frame's exact running bytecode, so an unreadable retired bytecode version declines to
bind instead of validating against the proc's current code. Removed procs retain their runtime
bytecode for paused and sleeping frames, so version bindings stay pinned until world shutdown
instead of being pruned when a proc leaves the source snapshot. Binding requires a complete
disassembly, checks exact declaration order against `local_names_for`, requires debug lines and
unambiguous file matches, and validates every `Variable::Local` operand against the lexical scope
active on its line. `catch (var/e)` is handled as a special case because both DreamMaker and dmasm
emit the catch store immediately after the `Try` target under the `try` block's final `DbgLine`.
Validated bindings compress into a run-length offset table.

`visible_locals` serves variables, hover, evaluation, completions, assignment, rendering, and data
breakpoints from one place. For sleeping frames (`depth == 0`), it steps back one word so a `Sleep`
at the end of a block resolves inside that block rather than on the following statement's `DbgLine`.
When paused at a hooked `DbgLine` on current bytecode, scope lookup applies the same preceding-line
semantics as frame location reporting (`Code::place(..., true)`) so a breakpoint on a no-code line
does not expose a declaration from the following line prematurely. Inside a declaring block, the
active declaration wins even without bytecode operands or after its final use. Outside all matching
blocks, the most recent preceding declaration wins to keep post-block visibility consistent with
existing debugger behavior. When source is missing, stale, ambiguous on the same line, or fails
validation, resolution falls back to bytecode operand ranking.

## Applies to

- `dmasm/compiler/src/compiler.rs`: `fold_condition_in_scope`
- `dmasm/reload/src/reload/locals.rs`: `LocalDeclaration`, `LocalBlock`, `LocalStatement`,
  `LocalScopes`, `has_repeated_ordinary_locals`, `scopes`, `scopes_in_proc`
- `auxtools-protocol/src/messages.rs`: `SourceGlobals`, `ProcLocalScopes`, `LocalDeclaration`,
  `LocalBlock`, `LocalStatement`
- `auxtools-cli/src/reload.rs`: `source_globals`, `local_scopes`
- `debug_server/src/code_index.rs`: `LocalOp`, `Code::read`, `Code::is_complete`,
  `Code::instruction_places`, `Code::scope_offset`, `select_running_code`, `exact_running`
- `debug_server/src/local_scopes.rs`: `SlotChoice`, `BoundScopes`, `record_source_scopes`,
  `pin_version`, `for_frame`, `bind`
- `debug_server/src/hot_reload.rs`: `store_source_globals`, `source_globals_given`,
  `current_source_globals`, `apply`, `apply_code`
- `debug_server/src/server/values.rs`: `visible_locals`, `resolve_visible_locals`, `frame_locals`
