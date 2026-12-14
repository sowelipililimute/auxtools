# Constructing a verb with a new name appends to BYOND's proc table

Using `new` on a verb with a new name (such as `new /mob/verb/auxtest_verb(M, "auxtest clone 1")`)
appends an entry to BYOND's proc table. `auxtest_grow_proc_table` relies on this to make the table
grow and move from DM, exercising the
[table reallocation rule](../auxtools/0014-byond-tables-are-grown-with-byonds-allocator-and-read-through-their-globals.md).

## Applies to

- `tests/auxtest_host/auxtest_host.dm`: `auxtest_grow_proc_table`
- `tests/auxtest/src/procs.rs`: `test_procs`
