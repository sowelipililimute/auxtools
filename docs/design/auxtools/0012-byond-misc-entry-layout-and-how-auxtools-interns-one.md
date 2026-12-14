# BYOND misc entry layout and interning

A BYOND misc entry is 12 bytes: word count (`u16`) at `0x0`, reference count (`u32`) at `0x4`, and
a pointer to the words at `0x8`.

On Linux builds before `515.1644`, misc interning is inlined, and the callable `misc_intern` takes
a 12-byte entry and takes ownership of its words buffer. Both the entry and the words buffer must
come from
[BYOND's allocator](0014-byond-tables-are-grown-with-byonds-allocator-and-read-through-their-globals.md)
and never Rust's, because BYOND takes them over and frees them. Other builds provide
`misc_intern_copy`, which copies the words instead.

BYOND shares misc entries that have identical words, and `intern_misc` takes a permanent reference
to the entry it gets back.

## Applies to

- `auxtools/src/runtime_tables.rs`: `MiscIntern`, `misc_intern`, `intern_misc`, `misc_words`
- `auxtools/src/bytecode_manager.rs`: `misc_entry`, `references`, `code_at`
- `auxtools/src/raw_types/misc.rs`: `Bytecode_V2`
