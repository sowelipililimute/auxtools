# auxtools Debugger

Debug, profile, and hot-reload BYOND worlds in VS Code with
[auxtools](https://github.com/auxtools/auxtools). The extension supports line, proc, instruction,
and data breakpoints, stepping by source line or bytecode instruction, sleeping-proc call stacks,
variable inspection and expression evaluation, live disassembly, instruction profiling, and
experimental hot reload, all without modifying your world's source.

The extension requires VS Code 1.80 or later on Windows or Linux and bundles both the `auxtools`
launcher and the debug library (`debug_server.dll` on Windows, `libdebug_server.so` on Linux). By
default it adds the launcher directory to `PATH` in VS Code terminals so CLI commands work there. It
registers `.dm` and `.dme` files for breakpoints and hover evaluation. Install a DM language
extension such as the [DM language client](https://github.com/SpaceManiac/vscode-dm-langclient) for
syntax highlighting and editing features.

Supported BYOND builds are `515.1637–515.1647` and `516.1648–516.1689`. See the
[auxtools repository](https://github.com/auxtools/auxtools) for supported BYOND builds, the
command-line workflow, static bug checking, and the `auxtools` Rust library.

## Getting started

Compile your world with DreamMaker first. For line breakpoints, make sure `#define DEBUG` is set in
your `.dme` before compiling so DreamMaker writes line numbers into the `.dmb`.

Press `F5` or run **auxtools: Debug in DreamDaemon** to launch your compiled `.dmb` in console
DreamDaemon (`dd.exe` on Windows, `DreamDaemon` on Linux):

- If the [DM language client](https://github.com/SpaceManiac/vscode-dm-langclient) is installed and
  its active environment has a compiled `.dmb`, `F5` and **auxtools: Debug in DreamDaemon** launch
  it directly. A launch configuration omitting both `dmb` and `dme` also resolves them from the
  active environment.
- Otherwise, the extension searches the workspace for `.dmb` files, launching the sole match or
  opening a picker when more than one exists.

On Windows, the extension opens DreamSeeker automatically when launching a world in DreamDaemon. Set
`auxtools.autoJoin` to `false` to disable auto-joining, or run **auxtools: Join with DreamSeeker**
at any time to open another client. Clients opened by the extension reconnect across reboots and
close when the world process exits unless `auxtools.closeDreamSeeker` is `false`. On Linux, launch
notifications and **auxtools: Join with DreamSeeker** offer to copy the world's `byond://` address
instead.

Use **Run Without Debugging** (`Ctrl+F5`) or set `"noDebug": true` to disable breakpoints, pausing,
and stepping while keeping hot reload active.

### Connecting multiple clients

BYOND allows only one client per key, so connecting a second guest on the same computer disconnects
the first. Run **auxtools: Join with DreamSeeker as a New Guest** (also in the status bar world
actions menu) for each extra client to assign a random `Guest-NUMBER` key and open DreamSeeker on
Windows (or copy the `byond://` address on Linux), keeping guests connected with distinct keys
across reboots and reconnects.

## Launch configurations

Add a configuration to `.vscode/launch.json` to customize how a world starts. **Add
Configuration...** provides starter templates:

```json
{
    "type": "auxtools",
    "request": "launch",
    "name": "Debug in DreamDaemon",
    "dmb": "${workspaceFolder}/world.dmb",
    "server": "dreamdaemon"
}
```

When the DM language client is installed, dynamic configuration fills in
`${workspaceFolder}/${command:dreammaker.getFilenameDmb}` for `dmb`,
`${workspaceFolder}/${command:dreammaker.getFilenameDme}` for `dme`, and
`dm: build - ${command:dreammaker.getFilenameDme}` as `preLaunchTask`.

| Option | Description |
| --- | --- |
| `dmb` | Path to the compiled `.dmb`. Defaults to the `.dmb` matching `dme` (or the DM language client's active environment when both are omitted). |
| `dme` | Path to the project `.dme`. Defaults to the `.dme` beside the `.dmb`. |
| `server` | Host program. Default: `dreamdaemon` (`dd.exe` on Windows, `DreamDaemon` on Linux, alias `dd`). On Windows, `dreamdaemon-gui` runs windowed `dreamdaemon.exe` and `dreamseeker` hosts and joins in `dreamseeker.exe`. |
| `defines` | Array of preprocessor defines used to build the `.dmb` (`NAME`, `NAME=VALUE`, or `-DA -DB=2`). |
| `hotReload` | Reload supported changes on save (default: `true`). |
| `noDebug` | Disable breakpoints, pausing, and stepping while keeping output, lifecycle controls, and hot reload (default: `false`). |
| `sleepingThreads` | Maximum number of sleeping procs shown in the Call Stack view while paused (default: `100`, `0` to hide). |
| `byondPath` | Path to a BYOND installation directory (containing `bin`, or `bin` itself), overriding `auxtools.byondPath` and automatic discovery. |
| `port` | TCP port the world listens on (`1–65535`). Omit to choose a free port automatically. |
| `args` | Arguments passed after the `.dmb`, replacing the defaults (`["-trusted"]`, plus `"-close"` for `dreamdaemon-gui` on Windows). |
| `env` | Environment variables (`{ "NAME": "VALUE" }`) passed to the world process. |
| `debugLibrary` | Path to a custom debug library (`debug_server.dll` on Windows, `libdebug_server.so` on Linux), overriding `auxtools.debugLibrary` and the bundled library. |

### SS13 Build Flags

When using the [SS13 Build Flags extension](https://github.com/spacestation13/SS13-BuildFlags),
auxtools appends the selected flags automatically on launch and restart whenever `preLaunchTask`
matches the SS13 Build Flags build task.

A configuration that omits `defines` picks up the selected flags automatically when
`ss13BuildFlags.injectionMode` is `cli-args`. Set `"defines": []` to opt out, or combine them with
custom defines using `"defines": ["${command:ss13BuildFlags.current}", "EXTRA"]`.

### Output, stop, reboot, and restart

Console DreamDaemon writes world output to the Debug Console, with clickable source links on runtime
error locations. `dreamdaemon-gui` and `dreamseeker` show output in their own windows. Across a
`world.Reboot()`, the debug adapter reconnects automatically and restores breakpoints and hot
reloads.

- **Stop** requests a graceful shutdown through `world/Del()`, and the launcher terminates the world
  if it has not exited after a short grace period. Press **Stop** a second time or choose
  **Disconnect** to terminate the world immediately.
- **Restart** runs `preLaunchTask` (if configured) and reboots the world in place with
  `world.Reboot()`, keeping the same process and port so connected clients reconnect and any rebuilt
  `.dmb` loads.
- **auxtools: Reboot World** (also in the status bar world actions menu and hot reload
  notifications) calls `world.Reboot()` in place without running `preLaunchTask`. It works in both
  launched and attached sessions.

## Attaching to a running world

Run **auxtools: Attach to Running World** (or use an `attach` launch configuration) to connect to
any local world started with the auxtools launcher, whether from another VS Code window or the
`auxtools` CLI. Multiple sessions can attach to the same world at once, each with its own
breakpoints, data breakpoints, and runtime error filters. Pausing pauses the world for every
session, and any session can resume it. Disconnecting leaves the world running.

```json
{
    "type": "auxtools",
    "request": "attach",
    "name": "Attach to Running World",
    "processId": "${command:auxtools.pickWorld}"
}
```

| Option | Description |
| --- | --- |
| `processId` | Process ID of the running world, or `"${command:auxtools.pickWorld}"`. If omitted, attaches to the sole running world or opens a picker. |
| `dme` | Path to the project `.dme`, if not beside the running `.dmb`. |
| `defines` | Preprocessor defines used to build the `.dmb`. Falls back to SS13 Build Flags when omitted. Set `[]` to disable. |
| `hotReload` | Enable hot reload from this session (default: `false`). |
| `sleepingThreads` | Maximum number of sleeping procs shown in the Call Stack view while paused (default: `100`). |

## Debugging features

### Breakpoints

Click the editor gutter to set a line breakpoint, or use **Add Function Breakpoint** with a proc
path such as `/mob/proc/Login` (append `#1` for the second definition, `#2` for the third, and so
on). Breakpoints follow their statements after a hot reload. With hot reload off, they refer to the
source the `.dmb` was compiled from, so edits since the build can shift them.

- **Conditions** are DM expressions evaluated in the paused frame. Falsy results skip the hit.
- **Hit counts** control which hits pause execution: `5` or `>= 5` pauses on the fifth hit and every
  hit after, `== 5` (or `= 5`) pauses on the fifth hit only, `% 5` pauses on every fifth hit, and
  `>`, `<`, and `<=` compare against the count. Only hits that satisfy the condition increment the
  counter.
- **Logpoints** print a message to the Debug Console without pausing. Interpolate DM expressions in
  braces (`health is {health} for {src}`), and double braces (`{{` and `}}`) for literal braces.
  Logpoints also support conditions and hit counts.

Open **Loaded Scripts** from the **...** menu of the Run and Debug view to browse files listed in
the world's debug information along with `stddef.dm`.

### Sleeping procs

While paused, the Call Stack view shows the active proc first, followed by sleeping procs (up to
`sleepingThreads`, default `100`). You can inspect stack frames, view or edit variables, and
evaluate expressions in sleeping procs just like active ones. Stepping a sleeping proc finishes once
that proc wakes up.

### Data breakpoints

While paused, right-click a variable in the Variables view and choose **Break on Value Change**. The
world pauses immediately after the variable's value changes, usually on the next line, and logs the
old and new values in the Debug Console. Assigning the same value does not pause or increment the
hit count.

Data breakpoints work on object variables, list entries (and associative list values), globals,
locals, arguments, `.` (dot), and pointer targets. A data breakpoint on a variable holding a list
triggers only when the variable is assigned a different list. Set one on a specific list entry to
detect changes inside the list.

Conditions may reference `value` (the new value) and `old` (the previous value), such as
`value < old`, and hit counts work the same way as other breakpoints. Because data breakpoints slow
execution while active, remove them when you are done.

### Runtime errors

In the Breakpoints view, **Runtime errors** pauses on uncaught runtime errors and thrown values (on
by default), **Caught runtime errors** also pauses on errors inside `try` blocks, and **Evaluation
runtime errors** (off by default) pauses on uncaught runtime errors triggered by Debug Console
evaluations.

While stopped on an evaluation runtime error, the Call Stack and Variables views show only the
evaluation's active call stack (with `(evaluation)` at the bottom) in read-only mode. Choose
**Continue** to let the evaluation finish and return to the previous pause (or to the running world),
or run `#abandon` in the Debug Console (or cancel the evaluation) to discard the result and skip
writing changes back to the selected frame. Abandoning cannot undo side effects or stop enclosing DM
code from running after BYOND handles the error. Stepping, variable edits, reloads, and nested
evaluations are disabled until you continue or abandon. Watch expressions, hovers, breakpoint
conditions, logpoints, and CLI `auxtools eval` never pause on this filter.

Click a filter's pencil icon to match messages case-insensitively with comma-separated substrings.
Prefix a term with `!` to exclude matching messages. For example, `bounds, null` pauses on messages
containing either word, `!libdreamluau, !rust_g` excludes messages containing either name, and
`list, !bounds` matches messages containing `list` unless they also contain `bounds`.

Runtime errors that do not trigger a pause are still printed to the Debug Console with clickable
links to the source file and line.

### Variables, hover, and evaluation

The Variables view displays **Locals** (including `.`), **Arguments** (including `src` and `usr`),
and **Globals** (with BYOND built-in constants under `(BYOND built-ins)`). Objects expand to their
variables (including built-in fields on `/vector`, `/pixloc`, `/callee`, and `/savefile`), pointers
expand to their target (`*`), and lists and alists expand to their entries. Hover over a variable to
see its DM type.

- **Set Value** evaluates a DM expression in the selected frame and assigns the result.
- **Copy as Expression** and **Add to Watch** generate an evaluatable path such as
  `mob.contents[3].name`.
- **Format > Hex** displays integer values in hexadecimal.

The Debug Console, Watch expressions, and breakpoint conditions accept DM expressions such as
`health / maxHealth` or `get_dist(src, usr) < 3`. When paused, name lookup checks locals and
arguments, then variables of `src`, then globals. A bare call `f()` calls `src.f()` if `src` has
that proc, or a global proc otherwise. While running, only globals are in scope.

`/obj/item::force` reads the initial value of a type's variable. In a paused frame, `__FILE__` and
`__LINE__` give the frame's file and line. In launched worlds, `auxtools_kept()` returns a
persistent list for keeping values across evaluations until the world reboots (for example,
`auxtools_kept()["m"] = m`).

Expressions can mutate variables and call procs. Because watch expressions re-run at every pause,
side effects in a watch expression change world state.

The Debug Console also accepts multi-statement proc bodies with local declarations, loops, and
`return`:

```dm
var/n = 0
for (var/mob/M in world)
    n++
n
```

A body returns its `return` value, its trailing expression, or `.` when it ends with a statement,
and can modify variables in the selected frame. For code that sleeps, run
`auxtools eval --spawn --wait` in the terminal.

Hovering over source code while paused reads a single expression in the selected frame without
executing code. The Debug Console provides completions (triggered by `.` and `:`) for visible
locals, arguments, `src` members, globals, global procs, object members, and `#` console commands.

Enter `#dis` (or `#disassemble`) in the Debug Console to print the bytecode of the selected frame's
proc, `#dis /proc/name [override_id]` for another proc, or `#help` for console command help.

### Disassembly

While paused, right-click a stack frame and choose **Open Disassembly View** to inspect dmasm
instructions, hexadecimal bytecode words, source lines, and the current instruction pointer.

Click beside an instruction address to set an instruction breakpoint. Instruction breakpoints
support conditions and hit counts and persist across world reboots.

When the Disassembly view has focus, **Step Over** and **Step Into** step by single bytecode
instruction instead of source line, with **Step Over** running called procs to completion. **Step
Out** always runs until the frame returns to its caller.

## Instruction profiling

Run **auxtools: Profile Instructions** (or choose **Profile Instructions** from the status bar world
actions menu) to start profiling. Click **Profiling** in the status bar (or run the command again)
to stop profiling and open the **Instruction timing** report beside your editor.

The left pane lists procs ranked by self time with a name filter and opens instruction-by-source-line
listings. Use the toolbar to switch **Time** between `total` and `per hit`, toggle **Include
calls**, and toggle **Show unexecuted instructions**. Click a `file:line` header to jump to that
source line in VS Code, or click a `LAB_...` jump target in operands to jump to that offset
(`Alt+Left` returns).

See [Instruction profiling](https://github.com/auxtools/auxtools/blob/master/docs/profiling.md#instruction-profiling)
for how timings are calculated and for CLI profiling (`auxtools profile`).

## Hot reload

When you save a source or resource file, the launcher compiles and applies supported changes
directly to the running world, including under **Run Without Debugging** (`Ctrl+F5`). The status bar
shows hot reload state (`Reading source`, `Hot reload`, `Reloading`, `Reboot needed`, `Rebuild
needed`, `Hot reload failed`, or `Hot reload off`). Click it to open the world actions menu. Each
reload is also logged in the Debug Console.

When an edit cannot be applied live, the Problems panel marks the affected lines and a notification
offers **Reboot** (calls `world.Reboot()` without running `preLaunchTask`) or **Restart** (runs
`preLaunchTask` and restarts). Skin and client script updates offer **Reconnect Clients** in a
notification so connected clients reload the updated interface or script.

See the [hot reload guide](https://github.com/auxtools/auxtools/blob/master/docs/hot-reload.md) for
supported changes, resource, skin, and script reloads, and runtime behavior.

## Commands and settings

### Commands

| Command | Availability | Description |
| --- | --- | --- |
| **auxtools: Debug in DreamDaemon** | Always | Launch a compiled `.dmb` in console DreamDaemon. |
| **auxtools: Attach to Running World** | Always | Attach to a local world started with the auxtools launcher. |
| **auxtools: Join with DreamSeeker** | Active session | Open DreamSeeker on the world (Windows) or copy its `byond://` address (Linux). |
| **auxtools: Join with DreamSeeker as a New Guest** | Active session | Assign a random key to the next guest login, then open DreamSeeker on the world (Windows) or copy its `byond://` address (Linux). |
| **auxtools: Reconnect Clients** | Active session | Ask connected clients to reconnect, or reboot the world instead when DreamSeeker hosts it. |
| **auxtools: Reboot World** | Active session | Reboot the world in place with `world.Reboot()` without running `preLaunchTask`. |
| **auxtools: Profile Instructions** | Active session | Start or stop instruction profiling and open the report. |
| **auxtools: Show World Actions** | Active session | Open the status bar QuickPick menu (join, reconnect, restart, reboot, profile, stop, and **Show Problems** when a reload is blocked). |

`auxtools.pickWorld` is also registered for use as `"${command:auxtools.pickWorld}"` in
`.vscode/launch.json`.

### Settings

| Setting | Default | Description |
| --- | --- | --- |
| `auxtools.byondPath` | `""` | Path to the BYOND installation directory containing `bin`. Leave empty to search `BYOND_SYSTEM`, the Windows registry and `Program Files` (Windows), or `~/byond`, `/usr/local/byond`, and `/usr/share/byond` (Linux). |
| `auxtools.launcherPath` | `""` | Path to a custom `auxtools` launcher binary. Leave empty to use the bundled launcher. |
| `auxtools.debugLibrary` | `""` | Path to a custom debug library (`debug_server.dll` on Windows, `libdebug_server.so` on Linux). Leave empty to use the bundled library. |
| `auxtools.addToTerminalPath` | `true` | Prepend the launcher directory to `PATH` in VS Code terminals so CLI commands work there. Open new terminals after changing this setting. |
| `auxtools.autoJoin` | `true` | Automatically open DreamSeeker when launching a world in DreamDaemon on Windows. |
| `auxtools.closeDreamSeeker` | `true` | Close DreamSeeker clients opened by the extension when their world process exits. |
| `auxtools.notifications` | All `true` | Toggle notification categories: `reconnect` (skin/script reload prompts), `join` (join or copy-address prompts when not auto-joined), `rebuild` (reboot/rebuild warnings), and `outdated` (files newer than the `.dmb` at startup). |

## License

GPL-3.0. See [LICENSE](https://github.com/auxtools/auxtools/blob/master/editors/vscode/LICENSE). The packaged extension includes the `auxtools` launcher and the
debug library.
