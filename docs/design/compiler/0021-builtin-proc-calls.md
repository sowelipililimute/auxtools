# Compiling built-in proc calls to match DreamMaker's arguments

Each built-in proc compiles to its own instruction with a fixed argument layout, and what
DreamMaker pushes often differs from the documented signature.

- When a call omits a parameter, DreamMaker usually pushes `null` and lets the instruction apply
  the real default. `BUILTINS` records what DreamMaker pushes, so many defaults in the table are
  `null` rather than the documented defaults.
- `BUILTINS` must stay sorted by the bytes of each name (uppercase before lowercase). Because
  `find` performs a binary search and nothing checks the order, an out-of-order entry is silently
  never found.
- DreamMaker accepts any argument count for `regex()` and passes the count to the instruction even
  though `regex()` uses at most two, so `BUILTINS` compiles it as a counted call with no upper
  limit.
- Outside `<<`, `browse()`, `browse_rsc()`, `output()`, and `load_resource()` return their first
  argument, and DreamMaker evaluates and drops the rest.
- `gradient()` takes its arguments as a list. When any argument is named, DreamMaker builds an
  associative list and keys the unnamed arguments by position.
- In `animate()` with only unnamed arguments after the object, DreamMaker compiles `NullAnimate` on
  the object alone and does not evaluate the other arguments. dmasm must not evaluate them either,
  or it would run code DreamMaker skips. A named argument creates an animation step.
- `animate(arglist(L))` with `arglist()` as the only argument compiles to the list expression
  followed by `Animate` with no list built, because `L` is the argument list. When `animate()` has
  `arglist()` next to other arguments, DreamMaker accepts mixed forms and silently drops arguments,
  whereas dmasm deliberately refuses every such mixed form with "`arglist()` cannot be used here"
  instead of reproducing the dropping.

## Applies to

- `dmasm/compiler/src/compiler/builtins.rs`: `Param`, `find`, `BUILTINS`
- `dmasm/compiler/src/compiler/builtin_procs.rs`: `browse`, `gradient`, and `animate` arms of
  `emit_code`
