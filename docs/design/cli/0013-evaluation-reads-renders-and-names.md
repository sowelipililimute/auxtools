# Read-only evaluation and frame parameter order

Clients evaluate hover and completion lookups automatically without the user asking, so they must
not run DM code that could call procs with side effects or sleep. Expressions compiled in a stack
frame also rely on a fixed parameter order shared between the debug server and external tools.

## `Read` and `Eval`

Indexing anything other than a list in BYOND can call `operator[]`, and any operator can call an
overload. Hovers are therefore sent as `Request::Read`, and completions read their base expression the same
way. Ordinary evaluations (Watch, `setExpression`, CLI commands, conditions, logpoints, and
unconfigured or shutdown evaluations) use `Request::Eval`. Only interactive Debug Console
evaluations (`context == "repl"`) in a configured debugging session with the opt-in `evalRuntimes`
filter enabled use `Request::EvalInteractive`, which may reply with `Response::EvalPaused` and
finish later on `Request::FinishEval`. While inspecting an evaluation runtime error, `Read` and
`Complete` refuse type paths so `text2path` cannot reinstall the active evaluation stub (see
[holding and lending the debug server](../debug-server/0053-holding-and-lending-the-debug-server.md)).

A read accepts only names, variables, and list entries whose keys are constants or are read the same
way. Anything else is refused as possibly running code (`RUNS_CODE`). Reading a type path outside
evaluation inspection still runs DM code (`text2path` through the evaluation stub), so a read, like
any server entry that runs DM, follows the rules in
[holding and lending the debug server](../debug-server/0053-holding-and-lending-the-debug-server.md).

`EvalError::still_running` means the evaluated code slept or BYOND moved it to the background, so it
continues running without returning a result (see
[what an evaluation caches and returns](../debug-server/0012-what-an-evaluation-caches-and-returns.md)).

## Parameter order for frame expressions

Tools that compile frame expressions the way the debug server does must pass names in the same
order, or names will map to different parameter slots:

- **Condition and log checks:** `.`, `usr`, `src`, the proc's arguments, then its locals
  (`dmasm_compile` takes them in this order).
- **Frame evaluations:** any names supplied by the request, then `args`, `.`, `usr`, `src`, the
  named arguments, the visible locals, and a name for the global variables.

## Applies to

- `auxtools-protocol/src/messages.rs`: `Request::Read`, `Request::Eval`, `Request::EvalInteractive`,
  `Request::FinishEval`, `Response::EvalPaused`, `Response::EvalFinished`, `Response::EvalBusy`,
  `EvalError`
- `auxtools-cli/src/adapter.rs`: `Adapter::evaluate`, `Adapter::continue_evaluation`,
  `Adapter::cancel_request`, `hover_refuses`
- `debug_server/src/server/reading.rs`: `read_expr_in`, `read`, `RUNS_CODE`
- `debug_server/src/server/values.rs`: `complete`
- `debug_server/src/assemble_env.rs`: `type_value`
- `debug_server/src/server/breakpoints.rs`: `expression_error`
- `debug_server/src/server/eval.rs`: evaluation path
- `tools/debug_client/src/bin/dmasm_compile.rs`
