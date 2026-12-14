# Re-checking type-dependent lookups when declarations change

Code whose compile-time lookup depends on declarations elsewhere is checked again when those
declarations change.

- **Untyped lookups:** `Changes::colon_names` tracks variable names that any type starts or stops
  declaring. Code doing an untyped `x:name` or `x:name()` lookup of such a name in DreamMaker's
  untyped positions (see [chain lookup](../compiler/0006-chain-lookup-of-vars-and-procs.md)) is
  checked again, so adding or removing a variable anywhere can recompile distant code using that
  name.
- **Proc return types:** A changed proc return type is tracked like a retyped variable, because a
  field read through the call's result is resolved from the declared return type.
- **`astype()` assignments:** An `astype(x)` assigned to a variable (directly or through `||`, `&&`,
  or `? :`) counts as a read of that variable's declared type, because changing that type changes
  the compiled code (see [implicit types](../compiler/0007-implicit-type-of-new-locate-astype.md)).

## Applies to

- `dmasm/reload/src/reload.rs`: `Changes::colon_names`, `colon_fields`, `colon_calls`,
  `colon_names_of`, `implicit_type_changes` (`destination_casts`), return type check in
  `compare_types`
