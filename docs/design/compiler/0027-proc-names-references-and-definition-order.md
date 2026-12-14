# Proc names, references, and definition order

Which definition a proc reference reaches depends on DreamMaker's ordering of a type's definitions
for that proc, which differs from the parser's order. DreamMaker also rejects several reference
forms that the parser accepts.

## Runtime names and parameters

- A dynamic call finds a proc by its runtime name: `set name`, or otherwise the proc's name with
  underscores replaced by spaces.
- BYOND omits `...` and absolute-path parameters from a proc's parameter list, so the compiler
  gives them no argument slots.

## Definition order

- Definition order decides which override `type::name()` reaches. An override keeps its source
  position, while a declaration takes the position of the type's first declaration of the same kind
  (`proc` or `verb`). An override can therefore precede the declaration. SpacemanDMM always puts
  the declaration first, so dmasm reorders them.
- In `stddef.dm`, the `proc` blocks of the types in `STDDEF_PROC_BLOCKS` precede all user code,
  which affects the definition order DreamMaker sees for those types.

## Proc references

- DreamMaker requires `/type/proc/name` to name the declaring type and refuses it otherwise. dmasm
  compiles it and warns `ProcPathNotDeclared`.
- `.proc/name` searches ancestor types.
- `type::name()` resolves, on the nearest type that defines the proc, to that type's last
  definition in DreamMaker's order. The declaration is reached with `.proc/name` rather than
  `type::name()`, and a path names only the first override (see
  [resolving proc paths as DreamMaker does](../debug-server/0040-resolving-proc-paths-as-dreammaker-does.md)).
- DreamMaker never resolves `type::name()` to a verb's declaration and refuses `type::verb()` when
  there is no override. dmasm refuses it too.
- When `type::name()` resolves to a type's second or later override, DreamMaker produces a reference
  to that override. It reads as text like `/T/name`, but calling it runs the later override, while a
  path such as `/T/name` names only the first override. A variable on another type that reads such a
  default through `type::var` receives the same reference, and so does a `list()` holding
  `type::name()`. The parser therefore folds a `type::name()` default to a path only when that path
  names the definition it resolves to. Otherwise it leaves the default unfolded and reports a hint,
  wherever `type::name()` appears in the default (alone or inside a larger expression such as
  `list(...)`), and variables that read that value through `type::var` are left unfolded too
  (without a hint of their own). dmasm then compiles such a default as an initializer and refuses it
  ("`type::proc()` targeting a type's second or later override"), because no path names that
  override. This holds for every object tree the parser builds.

## Applies to

- `dmasm/compiler/src/compiler/procs.rs`: `call_var`, `compile_proc_as`, `STDDEF_PROC_BLOCKS`,
  `definition_order`, `definition_order_at`, `last_definition`, `type_proc_path`, proc path lookup
