# Interactive debugging with `auxtools repl`

`auxtools repl` is an interactive, gdb-style debugger session for a live BYOND world. Unlike the
one-shot commands, it keeps one connection open, so breakpoints, watches, the selected frame and the
value history last for the whole session. It uses gdb's command names and abbreviations where the
idea carries over (`b`, `c`, `n`, `s`, `bt`, `p`, `f`, `up`, `finish`), and speaks DM where it does
not: expressions are DM, locations are `FILE:LINE` or `/type/proc/name`, and values print as DM
values.

```sh
auxtools repl                         # attach to the only running world
auxtools repl --pid 41230             # attach to this world
auxtools repl tgstation.dmb -D TESTING # launch a world, as 'launch --detach', and attach
auxtools repl --tui                   # start in the full-screen text UI
```

Type `help` at the prompt for the command groups, `help COMMAND` for one command, and `apropos WORD`
to search. A gdb command that does not apply to BYOND says why and what to use instead.

As in gdb, pressing Enter on an empty line repeats the last command (`list` continues the listing),
except commands that set or change something, such as `break`, `delete`, `set`, `call` or `quit`.
The repeat adds nothing to the command history, which also skips a command typed twice in a row.

## How gdb's ideas map onto a world

| gdb | auxtools REPL |
| --- | --- |
| Process | One running world. `attach PID` or `launch WORLD.dmb`; `worlds` lists them. |
| Stopped / running | Paused / running. A pause freezes the whole world: every proc, every client, the tick loop. |
| Thread | A DM call stack: the one that was running when the world paused, plus sleeping and spawned procs (`info threads`, `thread N`). Sleeping stacks can be inspected but not stepped. |
| Frame | A proc call in the selected stack; `#0` is innermost. |
| `$pc` | Proc and bytecode offset, shown by `info frame` and `stepi`. |
| Breakpoint | A line (`code/foo.dm:120`) or proc (`/mob/living/proc/death`) breakpoint with an optional DM condition. A proc without `#N` covers every definition; `#N` (zero-based, as in the CLI) picks one. |
| `dprintf` | A log point: `dprintf LOCATION, "FORMAT"` with `{expr}` interpolation, never stops. |
| Watchpoint | `watch EXPR`: stops just after the value changes; `old` and `value` are usable in its condition. |
| Catchpoint | `catch runtime [caught] [FILTER]`, `catch reload`, `catch reboot`. |
| `call` | DM evaluation in the selected frame. Code that sleeps is stopped; `call --spawn` runs it as the world's own proc next tick and waits for the result. |
| Registers, memory, `x`, `jump`, `return`, reverse execution | Not available; the REPL says so and suggests `print`, `info frame` or `disassemble`. |

## Sessions never strand a world

- `detach` removes this session's breakpoints and watches, resumes the world if this session paused
  it, and disconnects. The prompt stays open, and breakpoint definitions are kept for the next
  `attach` or `launch`.
- `quit` (or Ctrl-D) detaches and exits. If this session paused the world, it asks `The world is
  paused. Resume it and quit? (y or n)`; in batch mode it resumes without asking. A pause made by
  another debugger (VS Code or another session) is left alone.
- `kill` stops the world (as `auxtools stop --kill`) and always asks first.
- If the REPL is killed or its terminal closes, the debug server resumes a pause this session held
  `hold-max` seconds after the last debugger disconnects (default 60; `set hold-max SECONDS` or
  `set hold-max off`).
- A world this session launched keeps running after `quit`; the REPL prints the `auxtools stop`
  command for it.

On a reboot the session reconnects, prints `World rebooted (load N).`, and applies its breakpoints
and watches to the new load, reporting any that no longer resolve. On a hot reload it prints whether
the reload was applied and which breakpoints moved. A breakpoint on a file or proc the world does not
have yet stays pending and is retried after each reboot and reload.

## Running and stopping

`continue`, `next`, `step`, `finish`, `until`, `advance`, `stepi` and `nexti` wait until the world
stops again. Ctrl-C while waiting pauses the world (`Paused by user`); at the prompt it only clears
the line. `continue &` (or `c&`) resumes in the background, and stops then print above the prompt
without disturbing what you are typing. `interrupt` (alias `pause`) pauses a running world from the
prompt. `continue` on a running world waits for the next stop.

Each stop prints why (`Breakpoint 2, PROC(ARGS)`, `Watchpoint 5: EXPR` with old and new values,
`Runtime error: MESSAGE`, `Paused by user`, or `Paused (not by this session) …`), then the location
and the source line. `display EXPR` adds expressions to every stop, and `commands N` … `end` runs
REPL commands at each stop of breakpoint N (`silent` first suppresses the banner; ending with
`continue` makes a scripted tracepoint).

## Values and history

Every `print` result is numbered: `$1`, `$2`, …; `$` is the last value, `$$` the one before and
`$$N` N back. Use them in later expressions: `p $3.health`, `call $3.gib()`. Objects are held by
reference, so `$3.health` reads the live value, and history never keeps an object alive; a deleted
object reads as `<deleted>`. `keep $3` keeps one alive in `auxtools_kept()` until the world reboots.
`set $mob = usr` sets a convenience variable that lasts until the world reboots.

`print/x` prints integers in hex, `print/j` gives the CLI's JSON, and `print *EXPR` (or `p/v`)
expands an object's vars that differ from their defaults (`p/V` shows all). `set print elements`,
`set print characters` and `set print depth` limit how much is shown. `explore EXPR` walks into an
object or list one level at a time.

Expressions are evaluated by the same engine as `auxtools eval`. Their side effects are real:
assignments, proc calls, `new` and `del` persist in the world. When the world is running only
globals and global procs are in scope. `ptype`, `info types`, `info functions` and `rbreak` read the
project's `.dme` in the background (beside the `.dmb`, or `--dme FILE`).

## Source listings

`list`, the source line printed at each stop, `disassemble /s` and the TUI's source window highlight
DM: keywords, strings (including the text around `[...]` expressions in them), numbers, comments,
preprocessor directives and type paths. The file is read with SpacemanDMM's lexer, so block comments
and multi-line strings are coloured correctly. `set style sources off` turns it off, and output that
is not a terminal, `NO_COLOR` and `set style enabled off` print plain text.

## The text user interface

`--tui`, `tui enable`, `layout NAME` or Ctrl-X A switch to a full-screen view with the command line
at the bottom. The built-in layouts are `src`, `asm`, `split`, `vars` and `debug` (the default);
`tui new-layout NAME …` defines more with gdb's syntax, for example
`tui new-layout mine {-horizontal src 3 {vars 1 stack 1} 2} 3 log 1 status 0 cmd 1`. The last layout
is remembered for the next `--tui` start.

- The source window marks the current line with `>` and breakpoints in the margin (`B` hit, `b` not
  yet hit, `D` log point; `+` enabled, `-` disabled, `?` conditional). Clicking the margin toggles a
  breakpoint.
- The vars window is a tree: Enter or → expands an object or list, ← collapses, and values changed
  since the last stop are marked `*`.
- Async events (runtimes, output, log points, reloads, reboots) go to the log window.
- Ctrl-X O or `focus NAME` moves focus; arrows and PgUp/PgDn scroll the focused window, and ↑/↓
  are history in the command window. Ctrl-X S enters single-key mode (`c n s f i o u d w v p b`,
  `q` to leave).
- While the world runs, the source and asm windows keep the last stop and the vars and stack windows
  grey out; only the status and log windows update.

The TUI needs a terminal of at least 80×24 and is never used in batch mode. Leaving it never detaches
from or resumes the world.

## Scripts, batch mode and settings

- `~/.config/auxtools/replrc` runs at start. A project's `.auxtoolsrc` beside the `.dme` runs only if
  its directory was trusted with `add-auto-load-safe-path DIR` in replrc. `-nx` skips both.
- `source FILE` runs commands, `save breakpoints FILE` writes breakpoints for `source` to read back,
  `define NAME` … `end` makes a user command, and `alias NAME = COMMAND` an abbreviation.
- `auxtools repl --pid PID -batch -ex 'break code/x.dm:12' -ex continue -ex bt` runs the commands and
  exits, resuming the world if it paused it. `-x FILE` runs a file of commands. `-timeout SECONDS`
  limits how long an execution command waits in batch mode (exit code 2). Batch mode exits with 1 if
  a command failed and 3 if the world exited or rebooted during a command.
- When stdin is not a terminal, the REPL reads commands from it with no prompt, colour or paging, so
  scripts and agents can drive it.
- `set`/`show` cover `prompt`, `print elements|characters|depth|frame-arguments|runtimes|output`,
  `hold-max`, `confirm`, `pagination`, `listsize`, `style enabled|sources`, `tui mouse|border-kind|compact-source`
  and `log-size`. `NO_COLOR` turns colour off.

History is kept in `~/.local/state/auxtools/repl_history` (`%LOCALAPPDATA%\auxtools` on Windows).

## Limits

The debug server cannot stop a world before its code runs (`--paused` is refused, and `catch reboot`
pauses as soon as a rebooted world accepts the debugger), cannot report `finish`'s return value, and
does not say which debugger paused the world or when other debuggers attach. `finish` from an outer
frame steps out once per frame. A `commands` block runs in the REPL, so every hit is a round trip
that pauses the world briefly.
