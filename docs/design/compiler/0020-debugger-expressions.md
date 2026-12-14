# Compiling debugger expressions as procs

To evaluate expressions, watch expressions, and conditions in a paused frame, dmasm compiles each
expression into a small proc that runs outside the frame. The frame's locals, arguments, and `.`
are passed in as parameters, bare names must resolve as they would in the frame, and every exit
hands back any values the expression changed.

## Name resolution and globals

- In `ExprScope`, a bare name resolves to a parameter, then a `src` variable, and then a global. A
  bare call resolves to a `src` proc, then a global proc. Without a scope, other names and calls
  resolve as globals.
- BYOND declares `vars` at the root as a `const` with no value, so the compiler treats `vars` as a
  normal name (`src`'s variable, or else a global) rather than the root `const`.
- Globals are read and written directly in their own slots, using the same lookup as hot reload (see
  [finding the slots of statics and consts](../debug-server/0042-finding-the-slots-of-statics-and-consts.md)).
  Looking them up through `global.vars` does not work because `global.vars` cannot distinguish a
  global from a static of the same name (see
  [the global variable list](../auxtools/0016-the-global-value-table-holds-defaults-and-the-global-var-list-stays-sorted.md)).
  If statics sharing the global's name cannot be distinguished from it, the expression fails to
  compile.
- In a paused frame, a bare name that is not a frame local or argument resolves to a static of the
  frame's proc before `src` variables and globals (`ExprScope::static_local`), matching DreamMaker.
  The debug server checks slots read by the proc that reloads recorded as proc locals. For a name
  that is not a root variable of the source, any slot of that name read by the proc or assigned by
  the global init proc within the proc's lines counts as its static, excluding slots declared by a
  type. A proc reads a type static through a typed variable (`b.count`) from the static's slot, so
  excluding type-declared slots lets the name continue to `src` variables. For a root variable's
  name, when the source lists the proc as declaring a static of that name, the lookup takes the
  slots the proc reads as its own and those the global init proc assigns within its lines. Which
  block of the proc declares the static is ignored. If the proc declares a static of that name whose
  slot cannot be found (`CompileError::StaticNotFound`), or has several slots of that name, the
  expression fails to compile. Hover reads in a frame use the same resolution.
- The scope passes `global.vars` in as a parameter (`ExprScope::globals`), and `global.vars` reads
  that parameter. The debug server names the parameter `global vars` (`GLOBALS`) so no user
  variable can shadow it, because DM identifiers cannot contain spaces.

## Return values and places

- Every exit returns `list(result, params...)`, which `ExprReturn` in the debug server reads so the
  caller can copy changed values back into the frame. The caller must pass parameters in the order
  the compiled proc expects.
- `End` returns `.`. When `.` is a parameter, that parameter is the frame's own `.`.
- When debugger code uses the place of `a?.b?.c ||= v` (or `&&=`) as a value, each `?.` and `?[`
  jumps to the end and leaves a place on the stack rather than a value (`safe_place`).

## Applies to

- `dmasm/compiler/src/compiler.rs`: `ExprScope`, `ExprGlobal`, `emit_global_by_name`, exit
  rewriting in `compile_statements`, `safe_place` field
- `dmasm/compiler/src/compiler/follow.rs`: `Global` arm
- `dmasm/compiler/src/compiler/procs.rs`: `vars` check in `const_lookup`
- `debug_server/src/server/eval.rs`: `ExprReturn`, `GLOBALS`, `compile_and_run_expr`
- `debug_server/src/hot_reload.rs`: `evaluated_global`, `frame_static`, `WorldGlobals::own_static`
- `debug_server/src/server/reading.rs`: `global`, `named`
