# Recompiling only `type::var` readers when a default changes

Only `type::var` embeds a variable default's value or source location into compiled code. All other
reads of a variable go through the instance at run time. A changed or moved default therefore
recompiles only code that reads it with `type::var`, leaving instance reads untouched. Searching for
every use of the variable's name would recompile nearly the entire codebase for common names such
as `name` or `icon`, so it is not done.

A variable default can itself fold `type::var` or `type::proc()`, which means its value can change
when what it reads changes even if its own expression is untouched. Defaults are therefore compared
by both their expression and their folded value. A default whose expression stays the same but
whose folded value changed counts as changed, so a default that depends on another type's default
or proc follows it.

## Chained `type::var` defaults

When a default read with `type::var` itself reads another default with `type::var`, DreamMaker
compiles the inner default's expression and source line into the reading proc (checked two levels
deep on 516.1689 with debug information, where a proc reading `::z` through `::y` to `::x` records
all three lines). dmasm compiles the same way. A proc can therefore depend on a default's line
without naming that default, so searching only for a moved default's `::NAME` misses the proc.

Hot reload closes the set of changed or moved variable names over defaults that read a name in it
with `type::var`, repeating until no new name is added (`Snapshot::add_defaults_that_read`).
Matching is by variable name rather than by type, and any extra candidates this brings in cost only
compiling them before and after.

The list of which defaults read which names with `type::var` (`default_scope_reads`) is built once
per snapshot, on first use, and kept. Caching it is valid because an incremental reload never
changes a default's expression (it refuses edits that change a file's variables and only moves
defaults to new locations). Building it walks every default in the codebase (about 40 ms for
tgstation in a release build), so it is not rebuilt for each reload.

## Applies to

- `dmasm/reload/src/reload.rs`: `const_users`, `compare_types`, `var_default`,
  `Snapshot::default_readers`, `Snapshot::add_defaults_that_read`, `default_scope_reads`
