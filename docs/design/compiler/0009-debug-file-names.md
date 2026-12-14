# File naming in `DbgFile` instructions

`DbgFile` uses DreamMaker's include-path naming rather than project paths (see
[mapping debug file names](../cli/0031-mapping-debug-file-names.md)), and a wrong name sends the
debugger to the wrong file. The compiler does not compute these names: the caller supplies the
proc's file name in DreamMaker's form via `ProcSource::file` and a lookup for other files via
`ProcSource::file_names`. Callers compiling code from text, such as debugger expressions, have no
real file and supply a name themselves.

A `/type::var` read can switch files because its value is written where the variable's default is
defined. It records that line and emits `DbgFile` for that file, the next compound term records its
own line again, and the next `DbgLine` re-emits the proc's own `DbgFile`. If a `/type::var` default
from another file folds away, it emits no `DbgFile`, yet the next line still names the proc's file
again as if the read had switched files.

A file built directly rather than through a `.dme` is named by its full path. The comparison tool
therefore builds each case through a `world.dme` that includes `case.dm` so DreamMaker names it by
its include path, matching real builds. When DreamMaker's `DbgFile` name is a suffix (after a `/`)
of the path the tool expects, the tool takes DreamMaker's name.

## Applies to

- `dmasm/compiler/src/compiler/procs.rs`: `ProcSource::file`, `ProcSource::file_names`, and the
  `/type::var` read
- `dmasm/compiler/src/compiler.rs`: `Compiler::emit_ins`, `Compiler::emit_inner_expr`, `names_other_file`
- `dmasm/compiler/examples/compare_dreammaker/main.rs`: `run_case`
- `dmasm/compiler/examples/compare_dreammaker/compare.rs`: `DbgFile` check in `compare`
