# Allocating BYOND tables and reading them through globals

On Windows, BYOND allocates its internal tables from `ucrtbase.dll`'s heap while auxtools links its
C runtime statically and uses a separate heap. Because BYOND frees and reallocates these tables
itself, any memory BYOND will later free or reallocate (including the misc entries in
[BYOND misc entry layout and interning](0012-byond-misc-entry-layout-and-how-auxtools-interns-one.md))
must be allocated, grown, and freed with `crt_realloc` and `crt_free` (the C runtime's `realloc` and
`free`, from `ucrtbase.dll` on Windows), never Rust's allocator.

BYOND reallocates growable tables (such as the alist table and the proc table) as they grow, so any
DM code that runs can leave a cached pointer dangling. Read growable tables through their global
pointers on every access and never hold a table pointer across DM execution.

`functions` hands out `&'static Functions` references. To keep them from dangling across a shutdown,
`reset` only forgets the cached pointer in `LeakedCache` without freeing it, at the cost of one
small leaked allocation per shutdown.

## Applies to

- `auxtools/src/runtime_tables.rs`: `ucrtbase`, `crt_realloc`, `crt_free`, and every caller of
  `functions.crt_realloc`, `functions`, `LeakedCache`, `reset`
- `auxtools/src/list.rs`: `List::alist_pairs`
- `auxtools/src/raw_types/funcs.rs`: `ALIST_TABLE`, `ALIST_TABLE_COUNT`
