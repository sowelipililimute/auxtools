# What an evaluation caches and returns

Evaluated expressions are compiled, assembled, and run in the evaluation stub. Caching, macro
expansion, sleep and background detection, and expansion paths follow what BYOND does and what can
change between runs.

- **Compilation cache:** Compiled bytecode and compile errors are cached under `EvalCodeKey`, which
  includes the code generation advanced by every hot reload (including `add_types` within a reload)
  and every `Request::Defines`, so a cached compile error goes stale exactly when the code it was
  compiled against changes. Assembly failures (`CodeError::assembly`) are not cached because
  assembly looks up the world's resources, procs, and paths, which can change without a reload (for
  example, a resource file created for the debugger), so the next evaluation retries. Clearing the
  cache when full releases the reference each entry holds to every string its bytecode names (see
  [who holds references to strings](0034-who-holds-references-to-strings.md)).
- **Sleeping and backgrounded evaluations:** `world.loop_checks` (after about a million loop
  iterations) and `set background = 1` move a proc to the background, where it sleeps periodically.
  Code that sleeps or goes to the background keeps running without a result and replies with
  `still_running` set. `Evaluation::run_stub` detects sleeping by listing sleeping stacks with a
  stub frame before and after the call (`asleep_in`), not from the return value, because code can
  set `.` to a list and then sleep. A new sleeping stub frame means still running even if a list
  came back, except that code containing a `spawn` returns its list anyway because its spawned
  blocks also show up as sleeping stub frames.
- **Background flag:** The `background` field of `ExecutionContext` is read along the sleeping stack
  from the stub frame through every callee down to the innermost frame, because BYOND sets it on the
  frame whose loop tripped `world.loop_checks` (which can be a proc the evaluation called while the
  stub frame's own flag stays `0`). When no new sleeping stub frame is found, the flag is read from
  the context the evaluation's last instruction ran in.
- **Expansion paths:** Only plain expressions get Variables-view expansion paths. A statement body
  gets none, because expanding re-evaluates the path and the body has side effects.
- **Macro expansion and `__FILE__`/`__LINE__`:** `__FILE__` and `__LINE__` come from the paused
  frame's file and line (`frame_place`), the same location the stack trace shows. DreamMaker's
  `__FILE__` equals its debug file name as is, without normalization: a path relative to the `.dme`
  directory (for example, `code/sub/a.dm`), keeping `..` components for files included through `..`
  (for example, `code/sub/../other/b.dm`). The frame's debug file name can therefore be used
  directly. When the frame has no file for `__FILE__` or no line for `__LINE__`, `macros::expand`
  refuses the expression (including when a macro body names either one) before compilation on every
  evaluation path, because the statement-body compiler would otherwise substitute its own value
  instead of reporting an error.
- **Unknown-name macro hint:** Debug Console, Watch, `auxtools eval`, breakpoint conditions, and
  logpoint expressions pass unknown-name compile and proc-lookup errors through
  `Evaluation::unknown_name`, for both single expressions and statement bodies (such as
  `line 1: undefined variable: NOTHERE`). While the project's macros have not been sent yet,
  `Evaluation::unknown_name` appends the macro hint to every unknown name regardless of letter case,
  because without the macro table a macro cannot be told from any other unknown name. Once the
  project's macros have been sent, no macro hint is added because any project macro would already
  have been expanded. Hover reads (`read_expr`) bypass `Evaluation::unknown_name` by design and do
  not get the macro hint.
- **Interactive evaluation stops:** Only `Request::EvalInteractive` may pause on a runtime error. It
  truncates the inspection call stack at `/proc/auxtools_expr_stub` (shown as `(evaluation)` with no
  source file or line), labels the stub's parameter slots from the compiled `arg_names` because the
  stub proc itself declares no parameters, and restores the outer pause on `Request::FinishEval`.
  See [holding and lending the debug server](0053-holding-and-lending-the-debug-server.md) for the
  lent inspection loop and the abandonment limitation.
- **Breakpoint expression validation:** When setting or editing a conditional breakpoint or
  logpoint, `Breakpoints::trigger_error` compiles each expression with the same `ExprScope` rules
  as runtime evaluation (`with_expr_scope`) and checks emitted `CallGlob` and `CallGlobalArgList`
  targets against `AssembleEnv::proc_index` without running full assembly (avoiding resource
  resolution). Because the runtime `src` instance is not known when setting a breakpoint,
  `hot_reload::receiver_members` accepts members on the proc's declaring type, its ancestors, and
  its runtime subtypes (combining BYOND's type tables, linked procs, and the built-in object tree),
  and falls back to allowing `src` members if runtime tables cannot be read. While initial source
  macros are still being loaded, the adapter defers expression-bearing breakpoints and retries them
  before releasing `configurationDone`.

## Applies to

- `debug_server/src/server/eval.rs`: `EvalCodeKey`, `CodeError::assembly`, `compile_and_run_expr`,
  `handle_eval`, `handle_eval_interactive`, `eval_code`, `Evaluation::run_stub`, `asleep_in`,
  `Evaluation::unknown_name`, `frame_place`, `with_expr_scope`
- `debug_server/src/server/pause.rs`: `capture_eval_stack`, `Server::inspect_eval_runtime`
- `debug_server/src/server/breakpoints.rs`: `Breakpoints::expression_error`,
  `Breakpoints::trigger_error`, `Breakpoints::unresolved_global_call`, `Server::log_message`
- `debug_server/src/hot_reload.rs`: `code_changed`, `add_types`, `receiver_members`
- `auxtools-cli/src/adapter.rs`: `Adapter::expression_pending`, `Adapter::retry_macro_breakpoints`,
  `Adapter::finish_macros_pending`
- `debug_server/src/macros.rs`: `expand`, `located`, `Place`
