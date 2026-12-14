# Matching static and const local variables across a reload

BYOND stores a proc's static and const locals among the globals under the same name as any global of
that name, so the running world cannot tell them apart from variable names alone. At initial load
and after a rebuild, the CLI sends a cached `BuiltStatics` manifest so the server builds a
per-world ownership map before any reload runs (see
[finding the slots of statics and consts](../debug-server/0042-finding-the-slots-of-statics-and-consts.md)).
Each reload then carries `LocalReads` so the server can renumber and preserve that ownership map,
and fall back to read-order pairing when no manifest was sent.

A static's value lives in its slot: giving an existing static a new slot loses its value, sending
one the world already has allocates a second slot and runs its initializer again, and an unread
static is absent from its proc's bytecode. Without the manifest and read lists below, a reload that
redeclares a global could overwrite a static of that name, or the reverse.

## Read lists sent to the world

- `BuiltStatics`: cached from the built snapshot at initial load, resent on reboot, and refreshed
  only after a rebuild.
- `LocalReads`: sent for every reloaded proc whose old or new code has static or const locals so the
  world can update ownership and, without a manifest, find old slots from bytecode reads.
- `LocalReads::kept`: every new local matched to an old local by block position, including unread
  initializer-only locals and consts, so the world keeps and renumbers their slots in its ownership
  map.
- Removed procs: their reads are sent so their slots stay classed as locals after the proc is gone.
- Procs left as built: reads are sent for those whose statics are set up by global init so the world
  can find those slots, only when the request carries dmasm's global init proc, which is only for a
  world that rebooted after a reload (see
  [rebuilding the global init proc](../reload/0004-a-reboot-after-a-reload-runs-dmasms-global-init-proc.md)).
- `ShadowingProc`: sent for each proc declaring a static or const sharing a name with a redeclared
  global.

Compiled reads come in order. When dmasm cannot compile the old code, reads come instead from the
parsed body with line ranges (`parsed`).

## Which locals keep their slots

- A new local pairs with the old local at the same block position (see
  [matching by blocks](../reload/0016-static-and-const-locals-are-matched-by-their-blocks.md)) and
  keeps its slot in the per-world ownership map whether or not the old code read it (see
  [finding the slots of statics and consts](../debug-server/0042-finding-the-slots-of-statics-and-consts.md)).
- A kept const read by the new code is sent marked `constant`, so the world updates its existing
  slot with the new value. Initializers of new statics that run once count as reads by the new code.
- A genuinely new local (not in `kept`) is sent as a new static and receives fresh storage. An
  old-code local not read by the new code is omitted from `code.statics`, and an old static whose
  initializer runs at world start is omitted because its slot is resolved by the ownership map.
- When the old code did not read a kept non-computed static (or could not be compiled) and the new
  code now reads it, the CLI still includes its initial value in `code.statics`: with a resolved
  ownership map entry the world reuses the existing slot, if the entry is unresolved and
  replaceable (a const or an unread literal-default static) or no manifest was sent the world
  allocates fresh storage initialized to that value, and if the entry is unresolved and not
  replaceable (a computed or previously read static) the world refuses the reload.
- Static or const locals of one name that cannot be matched one to one (`Unmatched`, see
  [matching by blocks](../reload/0016-static-and-const-locals-are-matched-by-their-blocks.md))
  refuse the whole reload.

## Fallback reads from the parsed body

Without old bytecode, read order cannot be compared, so line numbers are compared instead as far as
DreamMaker's line assignment can be predicted from source. DreamMaker marks a statement with its
first line, but a call or operator on a later line can move the line forward for both the rest of
the statement and code before it. Here, DreamMaker assigns both reads to the second line:

```dm
return f(
    f(n, 0),
    global.n)
```

A parsed read's line range starts on the line where its statement, condition, `for` header, `switch`
case values, or parameter (for a parameter default) starts, and ends on the last line of any term in
the expression.

A bare name read before a static or const of that name is declared resolves to that declaration if
it is in the same block or an enclosing one (DreamMaker's `var_before_def`). The innermost block
wins, and declarations in ended or later nested blocks do not count. Because DreamMaker marks such
reads with line 0 in some places (`n++`, or a parameter default that is the bare name alone) and
with the statement or parameter line in others, the read counts on line 0 as well as on its own
lines. `ReadOf::Either` occurs only for a read of a later declaration when two declarations of that
name share a line. A parameter, an ordinary (non-static) local, a loop variable, or a non-static
`catch(var/...)` variable of the same name hides the static, and its reads are not recorded (a catch
variable hides it from the `catch` onward in the block enclosing the `try`). Without `var/`,
`catch(n)` writes the visible `n` and counts as a read of it, while `catch(var/static/n)` declares a
static (counted with the proc's other statics in source order) whose store counts as a read of that
static. A bare read of the name before a later `catch(var/static/n)` in the same block or an
enclosing one resolves to that catch static, as for a later `var/static` declaration. DreamMaker
gives the store of a catch parameter no line of its own, so it falls on the last line marked in the
`try` block, and in both cases the read's range runs from the `try` line to the furthest line
reached by any statement or expression in the `try` block.

Line by line, agreeing parsed reads covering a line decide that slot, while mixed kinds or
`ReadOf::Either` give no information. Nothing is told apart for that name if any slot is read on an
uncovered line, in another file, or as two different things, or if two locals would share a slot.
Without debug information, all reads count as one line, and a multi-line statement reading both a
local and a global of the name gives no information about either. A folded local const still gets a
`CONST`-flagged global slot in DreamMaker, so the ownership map resolves it when the manifest was
sent (see [finding the slots of statics and consts](../debug-server/0042-finding-the-slots-of-statics-and-consts.md)).
Without a manifest, the folded read leaves no slot in bytecode and the world allocates a slot if the
new code reads it.

## Applies to

- `auxtools-protocol/src/messages.rs`: `BuiltStatics`, `LocalReads`, `ParsedRead`, `ReadOf`,
  `ShadowingProc`, `HotReloadRequest`
- `auxtools-cli/src/code.rs`: `Code::give_globals`, `Watching::built_statics`
- `auxtools-cli/src/reload.rs`: `built_statics`, `unmatched_locals`, `shadowing_procs`,
  `without_existing_statics`, `removed_locals`, `owners_locals`
- `auxtools-cli/src/reload/reads.rs`: `parsed_reads`
- `debug_server/src/hot_reload.rs`: `ProcGlobals::told_apart_by_line`, `GlobalUses::lines_of`
