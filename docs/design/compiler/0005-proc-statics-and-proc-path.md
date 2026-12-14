# Identifying proc statics by `__PROC__` path and index

BYOND records a proc's `var/static` under its local name only, so two statics with the same name in
one proc cannot be told apart by name. dmasm identifies each proc static (`StaticScope::Proc`) by
the proc's `__PROC__` path and its index among that proc's statics of the same name, counted from 0
in source order. Local consts count in this index because a local const is a global too.

Changing the path format or the index counting breaks matching a reloaded proc's statics to the
running world's globals.

`__PROC__`, and therefore a static's path, is `/type/proc/name` (or `/verb/`) for the definition
that declares the proc and `/type/name` for every later definition, including a second definition
on the same type.

Inside a static's initializer, which runs in an initializer proc, `__PROC__` names the proc that
declares the static, and a bare `new` or `astype()` takes the static's declared type, as in the
declaration.

Before BYOND build 515.1644, DreamMaker rejects `__PROC__` everywhere except as the second argument
of `call(src, __PROC__)`. For those builds, dmasm accepts `__PROC__` as the second of two `call()`
targets without checking that the first target is `src`, and rejects it everywhere else.

## Applies to

- `dmasm/bytecode/src/operands.rs`: `GlobalVar`, `StaticScope`
- `dmasm/compiler/src/compiler/procs.rs`: `proc_path`, `compile_proc_as`
- `dmasm/compiler/src/compiler/term.rs`: the `call()` term and the `__PROC__` term
- `dmasm/compiler/src/target.rs`: `has_proc_macro`
