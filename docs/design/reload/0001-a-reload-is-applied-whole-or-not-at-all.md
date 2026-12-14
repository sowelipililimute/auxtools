# All-or-nothing hot reloads and deferred changes

The running world applies a `Plan` only when `Changes` has no refusal. Applying only the supported
part would leave the world in a state no build of either snapshot has, so any refusal rejects the
entire change set.

New parse errors can drop declarations from the parsed tree, making a lost declaration look like one
removed by an edit. `diff` refuses new parse errors before comparing any definition so a syntax
error can never delete definitions from the running world. An error counts as new unless the old
snapshot has the same error (same file and message, ignoring the line) at least as many times.

A parse error also hides definitions after it. Once it is fixed, those types, procs, and variables
appear as if new, though DreamMaker may already have built them into the world and adding them again
could create duplicate overrides. Because `refuse_hidden` cannot tell which additions were hidden,
the launcher refuses the whole change set whenever it adds any type, proc, or variable and an old
parse error is gone (one `FixedParseError` refusal per fixed error).

World settings and client settings stored in the world record are read only at startup, and
initializers of existing globals and statics already ran. Changes to them are deferred in
`Changes::deferred` and the whole change set is held, never applied in part. A changed initializer
of an existing global or static needs a reboot if
[the global init proc](0004-a-reboot-after-a-reload-runs-dmasms-global-init-proc.md) compiled, and a
rebuild if it did not. A new variable, or one that becomes static, gets its value at once. A changed
world setting, or client setting in the world record, always needs a rebuild, and
`Changes::settings_as_built` drops that deferral when the value equals the one the running build was
made with.

## Applies to

- `dmasm/reload/src/reload.rs`: `Plan`, `Changes`, `Changes::deferred`,
  `Changes::settings_as_built`, `diff`, setting check (`in_world_record`) in `var_default`
- `dmasm/reload/src/reload/global_init.rs`: `changed`, `global_init_proc`
- `auxtools-cli/src/reload.rs`: `refuse_hidden`
