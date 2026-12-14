# Showing values without a `vars` list

On BYOND 516, `vector`, `pixloc`, `callee`, and `savefile` have no `vars` list, so their fields
are hardcoded in `primitive_fields`. A `callee`'s fields can be read only while its proc runs.

BYOND does not reference-count a `savefile`'s `vars` list and reports "Bad ref" when it is
released, so that list must never be read and kept. Code listing an object's variables must check
`primitive_fields` before reading `vars` (`is_object` short-circuits on `primitive_fields`).
Reading `vars` on a typepath returns a value, not a list, so a value counts as an object only if it
has primitive fields or its `vars` is a list. `global` (the world value with ID `1`) also counts.

In an `alist`, numbers are keys, so entries are read as key and value pairs and their expressions
index by key only, never by position.

## Image `vars` on BYOND 516.1665–516.1668

On BYOND 516.1665–516.1668 (Linux and Windows), the `vars` list of every `/image` and
`/mutable_appearance` (`ValueTag::ImageVars`) has 60 built-in entries including `"pixloc"`, and
reading `pixloc` raises `undefined variable /var/pixloc`. Builds 516.1664 and 516.1669 list 59
built-in entries without `"pixloc"`. On an image subtype, BYOND lists variables declared by world
code first, with ancestors' variables before the subtype's, followed by the built-in names.

Counting an `ImageVars` list, reading an entry by position, and calling `Copy` or `Find` on it all
first convert the `ImageVars` list into an ordinary temporary associative list. For each variable
name, BYOND inserts a 32-byte node into the temporary list's red-black tree, installs a silent
exception guard on the current execution context's `throw_handler`, and reads the variable inside a
C++ `try`/`catch` block. When `pixloc` raises:

- From auxtools' direct calls, auxtools' runtime interceptor throws `AuxtoolsException` instead of
  BYOND's own exception, unwinding past BYOND's catch handler and past the temporary list's release.
  The leaked temporary list holds a reference to `img.vars`, leaving the image allocated without
  reusing its ID and occasionally writing a bare `BUG: Call stack:` line to the world log.
- From DM code (both in plain DreamDaemon without auxtools and in debugger evaluations), BYOND
  catches its own exception and releases the temporary list normally, so the image is freed and its
  ID is reused. However, when the tree's node freelist is empty, BYOND allocates a fresh node with
  `malloc` without zeroing its 8-byte value slot. Because `pixloc` throws before the loop writes
  that slot, releasing the temporary list calls `DecRefCount` on uninitialized heap bytes. Non-zero
  residue with an invalid tag or out-of-range refcounted ID can log `BUG: Bad ref` (and
  `BUG: Call stack:` for unknown tags) on both Linux and Windows 516.1665–516.1668. Whether a
  given call logs `BUG: Bad ref` depends on whether the node freelist is empty and what residue
  `malloc` returns in that 32-byte chunk.

Reading the image's variables by name works for 59 of the 60 built-in names (only `pixloc` fails),
and reading `vars` by key works too, with no leaked image and no `BUG:` lines. Through BYOND's
functions, only the list of names cannot be obtained.

On 516.1665–516.1668, auxtools therefore never counts or reads an `ImageVars` list by position. It
builds the name list in BYOND's order from the variables declared on the image's type (in the order
of the type's variable table) followed by a fixed table of the 60 built-in names these builds list,
and reads each variable by name. Unreadable variables (`pixloc` on these builds) display a fixed
message, and setting or adding a data breakpoint on an `ImageVars` entry by position is refused
with a fixed message while setting the image's variable itself works normally. Auxtools does not
rewrite evaluated expressions or patch BYOND's allocator to mask the uninitialized-node bug when
user expressions explicitly count or copy `img.vars` on these four builds.

## Applies to

- `debug_server/src/server/values.rs`: `primitive_fields`, `is_object`, the `alist` branch of the
  list reader, `image_listed_by_name`, `image_var_names`, `BUILDS_WHERE_IMAGE_VARS_NAME_PIXLOC`,
  `IMAGE_BUILTIN_VARS_NAMING_PIXLOC`
- `debug_server/src/server/render.rs`: `object_values`, `render`
- `debug_server/src/server/reading.rs`: `read`, `read_image_vars`
- `tests/dap_test/src/groups/variables.rs`: `BUILDS_WITH_UNREADABLE_IMAGE_VARS`
- `tests/debug_test/src/main.rs`: `BUILDS_WITH_UNREADABLE_IMAGE_VARS`
