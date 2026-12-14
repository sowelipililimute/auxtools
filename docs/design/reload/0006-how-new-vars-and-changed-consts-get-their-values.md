# Initializing new variables and updating global `const` values

BYOND's usual placeholder for a computed default (what `initial()` returns) would also become the
value on instances that already exist, so a hot reload never applies a computed value to existing
instances:

- A new global or static variable with an initializer gets a one-shot init proc (`NewVar::init`) and
  holds `null` until it runs.
- A new variable with a computed default gets `null`, with a warning. On a new type, `initial()`
  stays `null` until the world restarts, and on an existing type, existing instances and `initial()`
  both stay `null` until then.
- A changed computed default warns and is not applied to existing instances: they keep their current
  values while new instances get the new default. Existing instances stay at `null` only when a
  `static` variable stops being static and has a computed default.

A changed global `const` is written directly as a `Redeclared` entry with its new value, because no
compiled code writes a global `const` (its value is folded into readers), and the code it was folded
into is compiled again (see
[recompiling code affected by changed `const` values](0007-code-that-reads-a-changed-const-is-compiled-again.md)).

SpacemanDMM folds some `const` initializers that DreamMaker refuses as not constant: comparisons
(including inside parentheses and in any part of `? :`) and reads of `type` or `parent_type`. Rather
than refusing the reload, auxtools accepts them with a warning that a rebuild will fail. SpacemanDMM
also does not fold `static` or `tmp` initializers, so their value comes from SpacemanDMM's folded
constant when one exists, otherwise from simple evaluation, and if neither yields a value the
variable is treated as computed.

## Applies to

- `dmasm/reload/src/reload.rs`: `NewVar`, `Redeclared`, `new_var`, `var_default`, `var_constant`,
  `redeclare`, `static_initial`, `dm_refused_const`, `refused_const_warning`
