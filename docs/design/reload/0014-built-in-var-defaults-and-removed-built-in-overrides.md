# Built-in variable defaults and removed built-in overrides

Most built-in variables are fields of the type record, whereas `/sound`, `/particles`, `/exception`,
`/regex`, and `/icon` (and their subtypes) keep theirs as entries in the type's variable table under
the world's variable IDs. Such a type has an entry for a built-in variable only when it sets it, and
its built-in defaults go through `Plan::var_defaults` like other defaults.

When a reload sets a built-in default on a variable-table type with no entry for it yet, a new entry
is inserted keeping the table in key order (the name's string ID), using the world's existing
variable ID for that name or a newly added variable with a `null` default if the world has none.
When a type stops setting a built-in variable or changes parent, the inherited value is copied from
the parent's entry or field in the running world, and a variable-table type's own built-in entries
move with its variable table when it changes parent.

Once a built-in type overrides a built-in variable, BYOND's original default is not available at run
time, and the parent's value can differ (`mob` `layer` is `4`, `movable` `layer` is `3`). The reload
therefore takes BYOND's original defaults from SpacemanDMM (`dreammaker::runtime_builtin_default_in`
against `compiler::builtin_object_tree(byond)`), including defaults BYOND sets only at run time.
`builtin_base` also reads the target build's built-in tree so user-defined `/alist`, `/callee`,
`/pixloc`, and `/vector` types on BYOND 515 are not treated as built-in types.

- **Built-in type with its own default:** When a built-in type itself stops overriding a type-record
  variable that it has its own built-in value for, the original default is restored on the type and
  the subtypes that inherit it only for types whose SpacemanDMM defaults were checked against
  DreamMaker (`/atom` and its subtypes, `/image`, and `/mutable_appearance`). For any other built-in
  type (such as `/client`, whose `view` defaults to `world.view`), or a default that is not a
  constant the reload can set, the removal is refused (`BuiltinDefaultNotRestorable`).
- **Built-in type without its own default:** A built-in type with no built-in value of its own for
  the variable (`/obj` inherits `density` from `/atom`) copies the running parent's value like any
  other type rather than BYOND's original default, which would be wrong when a built-in ancestor
  still sets the variable in the project.
- **Other types:** Any other type that stops overriding a built-in default gets the running parent's
  value, copied to it and to the subtypes that inherit it (`Plan::builtin_inherited`), because that
  is what they now inherit. `name` and `text` are excluded.

For type-record variables, a restored or copied value reaches only new instances, with a
`BuiltinDefaultNewInstancesOnly` warning.

## Applies to

- `dmasm/reload/src/reload.rs`: `VAR_TABLE_BUILTINS`, `builtin_in_var_table`, `BuiltinInherited`,
  `inheriting`, `var_default`, `default_types`, `defined_on`, `declared_elsewhere`,
  `BUILTIN_DEFAULTS_CHECKED`, `builtin_defaults_checked`
- `dmasm/reload/src/reload_moved.rs`: `proc_moved_up`
- `dmasm/reload/src/reload_reparent.rs`: `builtin_base`
- `dmasm/reload/src/reload_retargeted.rs`: `type_call`, `declared_from`
- `debug_server/src/reload_inherit.rs`: `copy_builtin`, `copy_table_entry`, `builtin_in_table`,
  `prepare`, `apply`
- `debug_server/src/assemble_env.rs`: `visible_ancestors`, `type_proc`, `proc_path`
- `debug_server/src/hot_reload.rs`: `prepare_var_default`, `build_receiver_members`,
  `collect_builtin_receiver_members`, `receiver_proc_visible`
- `debug_server/src/reload_reparent.rs`: `prepare_one`
