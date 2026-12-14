# Reading and preserving `DbgFile` and `DbgLine` instructions

DreamMaker emits `DbgFile` and `DbgLine` instructions only in worlds built with `DEBUG`. Even in
`DEBUG` builds, several quirks in DreamMaker's output and in where paused or sleeping frames point
shape location lookup, stepping, and hot reload.

## Location lookup and stepping

DreamMaker can insert a `.dme` file and line between the source locations of a proc from an
included file, most often at the start of the last proc of an included file between two copies of
the same location (for example,
`DbgFile x.dm, DbgLine 10, DbgFile world.dme, DbgLine 7, DbgFile x.dm, DbgLine 10`).

- **Paused offsets:** At a paused offset, a `DbgLine` or `DbgFile` at that offset has not executed
  yet. `Code::place` with `before` treats it as not executed, returns the preceding location, and
  must not report the inserted `.dme` position.
- **Sleeping frames:** A sleeping frame's offset points after the sleep instruction, so
  `place_running` looks one word back and a `DbgLine` right after the sleep is not reported.
- **Break On Next:** Break On Next never stops on a `DbgLine` or `DbgFile`, and so never stops at
  the inserted `.dme` position.

## Reloaded code and line remapping

For nested includes, DreamMaker's debug file names can differ from paths relative to the project
directory, and a new compile can produce the same name with an added directory prefix. During a
reload, `adapt_debug_info` decides which debug instructions new bytecode keeps:

- A new proc keeps its `DbgFile` and `DbgLine` instructions only if the world's procs have them, so
  a non-`DEBUG` world gets no debug lines in reloaded or new procs and takes no line breakpoints in
  them.
- Changed code keeps its debug instructions only if the proc's original bytecode starts with
  `DbgFile`.
- DreamMaker's original file name is kept whenever the new name only adds a directory prefix.

When a reload shifts lines without changing bytecode, `remap_lines` updates only lines of the
proc's own file (the first file its bytecode names), leaving lines of other files such as the
`.dme` unchanged. Line `0`, which DreamMaker gives some code with no line of its own (for example,
a read of a static before its declaration), stays `0`.

## Applies to

- `debug_server/src/code_index.rs`: `Code::place`
- `debug_server/src/server/code.rs`: `Codes::place_running`, `place_of`, `frame_place`
- `debug_server/src/instruction_hooking.rs`: `BreakOnNext` arm of `Server::handle_instruction`
- `debug_server/src/hot_reload.rs`: `adapt_debug_info`, `remap_lines`, `map_line`
