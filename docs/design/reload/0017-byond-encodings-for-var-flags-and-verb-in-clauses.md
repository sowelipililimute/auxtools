# BYOND encodings for variable flags and verb `in` clauses

Because the world applies a reload plan using BYOND's own values, the plan stores variable flags,
built-in verb `in` clauses, and `set src` in BYOND's encodings. `var_flags`, `ChoiceSource`, and
`InClause` in `dmasm/bytecode/src/encodings.rs` hold BYOND's binary values, not auxtools' own.

In variable flags, a `const` always sets the `static` bit as well, and a global always sets the
`static` bit.

A built-in verb `in` clause is one word with the kind in the low byte and the range in the byte
above: `NO_RANGE` when none is given, and `NOT_RANGED` for kinds that take no range. An argument
with no `in` clause encodes as `View` with `NO_RANGE`, not as `None`, and both `usr` and
`usr.contents` encode as `Usr`. The `view`, `oview`, `range`, and `orange` clauses take an optional
integer range below `NO_RANGE` and may also name `usr`. Any clause that is not built in is kept from
the running world (`InList::Kept`) or compiled (`InList::New`), and an `in` list compiled into a
proc encodes as kind `List` with the proc's index in BYOND's `in` list table in the bits above it
(`(index << 8) | 0x40`) instead of a range.

`input()` takes kind and range as separate operands of `Input` and `InputColor`: kind `List` for a
list on the stack, `0` for no list, and range `0`, except that DreamMaker emits `NO_RANGE` with
`List` when the list is a one-argument `view`, `oview`, `range`, or `orange` call that is not a
built-in source and is evaluated onto the stack.

`set src = usr` encodes as kind `UsrSelf` and `set src = usr.loc` as `UsrLoc`, both with range
`SETTING_UNRANGED`. A proc with no `set src` holds `SETTING_UNRANGED` with kind `0`. In a proc's
settings word, the range byte comes before the kind byte.

## Applies to

- `dmasm/bytecode/src/encodings.rs`: `var_flags`, `ChoiceSource`, `InClause`
- `dmasm/reload/src/reload.rs`: `NewVar`, `Redeclared`, `byond_flags`, `InList`, `builtin_in_list`,
  `verb_src`, `ProcSettings::packed`
- `dmasm/compiler/src/compiler/term.rs`: `emit_input`, `input_source`
- `debug_server/src/hot_reload.rs`: `declared_global`, `prepare_new_var`, `prepare_redeclared`,
  `in_list_proc`
