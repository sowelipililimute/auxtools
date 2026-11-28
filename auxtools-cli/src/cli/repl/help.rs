pub struct Cmd {
	pub name: &'static str,
	pub aliases: &'static [&'static str],
	pub group: &'static str,
	pub usage: &'static str,
	pub text: &'static str,
	pub example: &'static str
}

pub const GROUPS: &[(&str, &str)] = &[
	(
		"breakpoints",
		"Making the world stop at certain points: breakpoints, log points, watches, catchpoints"
	),
	("running", "Running, stepping and pausing the world"),
	("stack", "Examining the stack and sleeping procs"),
	("data", "Examining and changing values"),
	("files", "Reading source and bytecode"),
	("world", "Attaching, launching and managing the world"),
	("support", "Help, settings, scripting and user commands"),
	("tui", "The full-screen text user interface")
];

macro_rules! cmd {
	($name:literal, [$($alias:literal),*], $group:literal, $usage:literal, $text:literal, $example:literal) => {
		Cmd { name: $name, aliases: &[$($alias),*], group: $group, usage: $usage, text: $text, example: $example }
	};
}

pub const COMMANDS: &[Cmd] = &[
	cmd!(
		"break",
		["b", "br", "bre", "brea"],
		"breakpoints",
		"break [LOCATION] [if CONDITION]",
		"Set a breakpoint. LOCATION is FILE:LINE (relative to the .dme), LINE in the current file, /type/proc/name for every definition of a proc, \
		 or /type/proc/name#N for one definition (zero-based, as the CLI). A line with no code moves to the next line that has code. CONDITION is \
		 DM evaluated in the hitting frame. With no LOCATION, breaks at the selected frame's line. Locations that do not exist in this load stay \
		 pending and are retried after a reboot or hot reload.",
		"break code/modules/mob/living/life.dm:214 if breath == null"
	),
	cmd!(
		"tbreak",
		[],
		"breakpoints",
		"tbreak LOCATION [if CONDITION]",
		"Set a temporary breakpoint: like break, but deleted after its first hit.",
		"tbreak /mob/living/proc/death"
	),
	cmd!(
		"rbreak",
		[],
		"breakpoints",
		"rbreak [-f] PATTERN",
		"Set a breakpoint on every proc whose path matches PATTERN (a glob with * and ?, or a substring). Proc paths come from parsing the \
		 project's .dme. Refuses more than 200 matches unless -f is given.",
		"rbreak /obj/machinery/*/proc/process"
	),
	cmd!(
		"condition",
		[],
		"breakpoints",
		"condition N [CONDITION]",
		"Set or clear the DM condition of breakpoint or watchpoint N. A condition that raises a runtime error skips the hit and is reported once.",
		"condition 3 src.health < 10"
	),
	cmd!(
		"ignore",
		[],
		"breakpoints",
		"ignore N COUNT",
		"Skip the next COUNT hits of breakpoint N. Each skipped hit pauses the world briefly and resumes it.",
		"ignore 2 100"
	),
	cmd!(
		"hits",
		[],
		"breakpoints",
		"hits N [EXPR]",
		"Set the server-side hit condition of breakpoint N, as the CLI and VS Code: N (that hit and later), =N, >N, >=N, <N, <=N or %N (every Nth). \
		 Hits count from 1 and the count resets when the condition changes. No EXPR clears it.",
		"hits 1 %100"
	),
	cmd!(
		"dprintf",
		[],
		"breakpoints",
		"dprintf LOCATION, \"FORMAT\" [if CONDITION]",
		"Set a log point: print FORMAT at each hit without stopping. {EXPR} interpolates DM evaluated in the hitting frame; {{ and }} are literal \
		 braces. Same format as 'auxtools trace --log'.",
		"dprintf /mob/living/proc/death, \"death: {src} gibbed={gibbed} by {usr}\""
	),
	cmd!(
		"commands",
		[],
		"breakpoints",
		"commands [N]  ...  end",
		"Give REPL commands to run each time breakpoint N (default: the last one set) stops the world. A first line of 'silent' suppresses the stop \
		 banner; ending with 'continue' makes a scripted tracepoint. The commands run in the REPL, so each hit is a round trip that pauses the \
		 world briefly.",
		"commands 1\n  silent\n  print src.health\n  continue\nend"
	),
	cmd!(
		"watch",
		[],
		"breakpoints",
		"watch EXPR [if CONDITION]",
		"Stop just after the value of EXPR changes. When paused, EXPR may use the selected frame's locals and src; while running, only globals and \
		 object references. In CONDITION, 'old' and 'value' are the previous and new values. A watch on a local ends when its frame returns.",
		"watch alert_level if value < old"
	),
	cmd!(
		"catch",
		[],
		"breakpoints",
		"catch runtime [caught] [FILTER] | catch reboot | catch reload",
		"Set a catchpoint. 'catch runtime' stops on uncaught runtime errors (with 'caught', also on those inside try). FILTER is comma-separated, \
		 case-insensitive text; prefix a term with ! to exclude it, as 'auxtools wait pause --runtime-filter'. 'catch reload' pauses just after a \
		 hot reload is applied. 'catch reboot' pauses as soon as a rebooted world accepts the debugger; the debug server cannot stop it before \
		 world/New() runs.",
		"catch runtime 'list index out of bounds,!libdreamluau'"
	),
	cmd!(
		"delete",
		["d"],
		"breakpoints",
		"delete [N...]",
		"Delete breakpoints, watchpoints, dprintfs or catchpoints by number or range (3-5). With no argument, asks and deletes them all.",
		"delete 2 4-6"
	),
	cmd!(
		"disable",
		["disa", "dis"],
		"breakpoints",
		"disable [N...]",
		"Disable breakpoints without deleting them. With no argument, disables all.",
		"disable 3"
	),
	cmd!(
		"enable",
		["en"],
		"breakpoints",
		"enable [once] [N...]",
		"Enable breakpoints. 'enable once N' disables N again after its next hit. With no argument, enables all.",
		"enable once 2"
	),
	cmd!(
		"continue",
		["c", "cont", "fg"],
		"running",
		"continue [N] [&]",
		"Resume the paused world and wait until it stops again. With N, ignore the current breakpoint N-1 more times. A trailing & (or c&) resumes \
		 in the background and returns to the prompt; stops then arrive as events. Ctrl-C while waiting pauses the world where it is.",
		"continue"
	),
	cmd!(
		"next",
		["n"],
		"running",
		"next [N]",
		"Step over proc calls by source line, N times. Applies to the stack that was running when the world paused.",
		"next 3"
	),
	cmd!(
		"step",
		["s"],
		"running",
		"step [N]",
		"Step into proc calls by source line, N times. A call into a native proc or one without line information is stepped over.",
		"step"
	),
	cmd!(
		"finish",
		["fin"],
		"running",
		"finish",
		"Run until the selected frame returns, then show the caller. From frame N this steps out N+1 times. The debug server cannot report the \
		 return value, so 'Value returned' is not shown.",
		"up\nfinish"
	),
	cmd!(
		"until",
		["u"],
		"running",
		"until [LOCATION]",
		"Run to LOCATION with a temporary breakpoint. With no argument, run to the next line after the current one in this proc, which gets out of \
		 a loop.",
		"until"
	),
	cmd!(
		"advance",
		[],
		"running",
		"advance LOCATION",
		"Run to LOCATION with a temporary breakpoint.",
		"advance code/game/objects/items.dm:300"
	),
	cmd!(
		"stepi",
		["si"],
		"running",
		"stepi [N]",
		"Step one bytecode instruction, into calls, and print the next instruction.",
		"stepi"
	),
	cmd!(
		"nexti",
		["ni"],
		"running",
		"nexti [N]",
		"Step one bytecode instruction, over calls, and print the next instruction.",
		"nexti"
	),
	cmd!(
		"interrupt",
		["pause"],
		"running",
		"interrupt",
		"Pause the running world: every proc, every client and the tick loop. The same as Ctrl-C while waiting.",
		"interrupt"
	),
	cmd!(
		"backtrace",
		["bt", "where"],
		"stack",
		"backtrace [N|-N] [full]",
		"Print the selected stack, innermost frame first. N limits to the innermost N frames, -N to the outermost N. 'full' adds each frame's \
		 locals.",
		"bt 3"
	),
	cmd!(
		"frame",
		["f"],
		"stack",
		"frame [N]",
		"Select frame N (0 is innermost) and print it. print, eval, info locals and watch use the selected frame.",
		"frame 2"
	),
	cmd!("up", [], "stack", "up [N]", "Select the frame N levels out (toward the caller).", "up"),
	cmd!(
		"down",
		["do"],
		"stack",
		"down [N]",
		"Select the frame N levels in (toward the innermost frame).",
		"down"
	),
	cmd!(
		"thread",
		["t"],
		"stack",
		"thread [N] | thread apply all|N... COMMAND",
		"Select stack N from 'info threads' for inspection. Sleeping and spawned procs can be inspected but not stepped. 'thread apply all bt' \
		 prints every stack.",
		"thread apply all bt"
	),
	cmd!(
		"print",
		["p", "inspect"],
		"data",
		"print[/FMT] [EXPR] | print *EXPR",
		"Evaluate DM in the selected frame and print it as $N = VALUE. FMT: x (hex), j (the CLI's JSON), v (object vars that differ from their \
		 defaults, also *EXPR), V (all vars). Use $N, $, $$, $$N and $name in later expressions; objects are held by reference, so they read the \
		 live value. Side effects (assignments, proc calls, new, del) are real and persist in the world. With no EXPR, prints the last value again.",
		"print $1.loc"
	),
	cmd!(
		"call",
		[],
		"data",
		"call EXPR | call --spawn EXPR",
		"Like print, but prints nothing for null. With --spawn, runs code that may sleep as the world's own proc on the next tick and waits for its \
		 result (Ctrl-C stops waiting, not the proc).",
		"call --spawn src.gib()"
	),
	cmd!(
		"eval",
		["dm"],
		"data",
		"eval STATEMENTS | eval  ...  end",
		"Run DM statements in the selected frame, separated by ;, or on following lines ended by a line saying just 'end'. Prints the return value \
		 or the last expression.",
		"eval var/n = 0; for(var/mob/M in world) n++; return n"
	),
	cmd!(
		"display",
		["disp"],
		"data",
		"display[/FMT] EXPR",
		"Print EXPR every time the world stops. With no argument, prints the displays now.",
		"display src.health"
	),
	cmd!(
		"undisplay",
		[],
		"data",
		"undisplay [N...]",
		"Stop displaying expressions. With no argument, asks and removes them all.",
		"undisplay 1"
	),
	cmd!(
		"explore",
		[],
		"data",
		"explore EXPR",
		"Drill into an object's vars or a list's entries one level at a time: pick a number to go in, .. to go back, q to stop.",
		"explore src"
	),
	cmd!(
		"ptype",
		[],
		"data",
		"ptype EXPR | ptype /type/path",
		"Show a type's path, parent chain and the vars it and its parents declare or override, with their defaults (needs the project's .dme). For \
		 a value, its type.",
		"ptype /mob/living"
	),
	cmd!(
		"whatis",
		[],
		"data",
		"whatis EXPR",
		"Show the type of EXPR's value: a type path, num, text, null or /list.",
		"whatis src.loc"
	),
	cmd!(
		"keep",
		[],
		"data",
		"keep $N",
		"Keep the object in history entry $N alive by putting it in auxtools_kept() until the world reboots. History otherwise holds only \
		 references, so it never changes when objects are garbage collected.",
		"keep $3"
	),
	cmd!(
		"list",
		["l"],
		"files",
		"list [LOCATION] | list -",
		"Show source lines around a location, or the selected frame. 'list' again continues, 'list -' goes back. The margin shows B for a \
		 breakpoint that has been hit, b for one not yet hit, D for a log point and > for the selected line; lines with code have a colon after the \
		 number.",
		"list code/life.dm:20"
	),
	cmd!(
		"disassemble",
		[],
		"files",
		"disassemble [/s] [PROC]",
		"Print the bytecode of the selected frame's proc or the named one. /s interleaves source lines; => marks the current offset.",
		"disassemble /s /mob/living/proc/Life"
	),
	cmd!(
		"info",
		["i", "inf"],
		"support",
		"info SUBCOMMAND",
		"Show information: breakpoints (b), frame (f), locals, args, threads, display, source, line, proc, types, functions, world.",
		"info breakpoints"
	),
	cmd!(
		"attach",
		[],
		"world",
		"attach [PID]",
		"Attach to a running world with the debug library. With no PID, attaches if exactly one compatible world is running.",
		"attach 41230"
	),
	cmd!(
		"detach",
		[],
		"world",
		"detach",
		"Remove this session's breakpoints and watches, resume the world if this session paused it, and disconnect. The world keeps running and the \
		 prompt stays open. Breakpoint definitions are kept for the next attach.",
		"detach"
	),
	cmd!(
		"launch",
		["run", "r", "start"],
		"world",
		"launch WORLD.dmb [-D NAME[=VALUE]]... [OPTIONS] [-- ARGS]",
		"Start a world under auxtools, as 'auxtools launch --detach', and attach to it. OPTIONS are --port N, --dme FILE and --byond PATH, as for \
		 'auxtools launch'. The world starts running immediately and keeps running after quit unless you 'kill' it.",
		"launch tgstation.dmb -D TESTING"
	),
	cmd!(
		"kill",
		["k"],
		"world",
		"kill",
		"Stop the world with world.Del(), terminating it if it does not exit, as 'auxtools stop --kill'. Always asks first.",
		"kill"
	),
	cmd!(
		"reboot",
		[],
		"world",
		"reboot",
		"Reboot the world with world.Reboot(). The session survives: breakpoints and watches are applied to the new load.",
		"reboot"
	),
	cmd!(
		"reconnect",
		[],
		"world",
		"reconnect",
		"If the debugger's connection was lost, connect again. Otherwise ask connected players to reconnect, as 'auxtools reconnect'.",
		"reconnect"
	),
	cmd!(
		"worlds",
		[],
		"world",
		"worlds  (also: list worlds)",
		"List local worlds with the debug library, as 'auxtools list'.",
		"worlds"
	),
	cmd!(
		"log",
		[],
		"world",
		"log [runtimes|reloads|output|world|spawned] [N|all] [follow]",
		"Show the last N (default 20) journal entries, as 'auxtools log'. 'follow' streams new entries until Ctrl-C.",
		"log runtimes 5"
	),
	cmd!(
		"trace",
		[],
		"world",
		"trace LOCATION... [--by EXPR|caller] [--for S] [--count N] [OPTIONS]",
		"Log or count hits without pausing, as 'auxtools trace', in the foreground. OPTIONS are --if CONDITION and --log MESSAGE. Ctrl-C ends it \
		 and prints the summary.",
		"trace /mob/proc/Life --by caller --for 5"
	),
	cmd!(
		"profile",
		[],
		"world",
		"profile [/PROC...] [--for S] [--top N] [--html FILE]",
		"Profile instructions, as 'auxtools profile', in the foreground. Ctrl-C ends it and prints the report.",
		"profile --for 10"
	),
	cmd!(
		"reload",
		[],
		"world",
		"reload wait",
		"Wait for the next hot reload and report it.",
		"reload wait"
	),
	cmd!(
		"quit",
		["q", "exit"],
		"world",
		"quit",
		"Detach and exit. If this session paused the world, asks whether to resume it and quit. Ctrl-D does the same.",
		"quit"
	),
	cmd!(
		"help",
		["h"],
		"support",
		"help [COMMAND|GROUP]",
		"List command groups, the commands in a group, or one command's syntax, description and example.",
		"help break"
	),
	cmd!(
		"apropos",
		[],
		"support",
		"apropos WORD",
		"Search the help text of every command.",
		"apropos watch"
	),
	cmd!(
		"set",
		[],
		"support",
		"set SETTING VALUE | set var LVALUE = EXPR | set $NAME = EXPR",
		"Change a setting (see 'show'), assign to DM (as 'set var'), or set a convenience variable, which is held like a history value and reads \
		 <gone after reboot> after a reboot. Settings: prompt, print elements, print characters, print depth, print frame-arguments \
		 none|scalars|all, print runtimes, print output, hold-max SECONDS|off, confirm, pagination, listsize, style enabled, style sources, tui \
		 mouse, tui border-kind ascii|acs|space, tui compact-source, log-size.",
		"set print elements 20"
	),
	cmd!(
		"show",
		[],
		"support",
		"show [SETTING] | show values | show version",
		"Show settings, the value history, or the version.",
		"show hold-max"
	),
	cmd!(
		"source",
		[],
		"support",
		"source FILE",
		"Run the commands in FILE, such as a file written by 'save breakpoints'.",
		"source breakpoints.txt"
	),
	cmd!(
		"save",
		[],
		"support",
		"save breakpoints FILE | save tui-layouts FILE",
		"Write breakpoints (or custom TUI layouts) as REPL commands that 'source' reads back.",
		"save breakpoints bp.txt"
	),
	cmd!(
		"define",
		[],
		"support",
		"define NAME  ...  end",
		"Define a user command from the following lines. $arg0, $arg1... are its arguments and $argc their count.",
		"define hp\n  print $arg0.health\nend"
	),
	cmd!(
		"document",
		[],
		"support",
		"document NAME  ...  end",
		"Give a user command its help text.",
		"document hp\n  Print a mob's health.\nend"
	),
	cmd!(
		"alias",
		[],
		"support",
		"alias NAME = COMMAND",
		"Make NAME run COMMAND, with any arguments appended.",
		"alias bb = break /proc/bad"
	),
	cmd!(
		"add-auto-load-safe-path",
		[],
		"support",
		"add-auto-load-safe-path DIR",
		"Trust project .auxtoolsrc files in DIR and its subdirectories. Put this in ~/.config/auxtools/replrc: a cloned repository should not run \
		 commands against your world on its own.",
		"add-auto-load-safe-path ~/code/tgstation"
	),
	cmd!("echo", [], "support", "echo TEXT", "Print TEXT. \\n is a newline.", "echo checking...\\n"),
	cmd!(
		"tui",
		[],
		"tui",
		"tui enable | disable | new-layout NAME SPEC | window width NAME N",
		"Turn the full-screen text UI on or off (also Ctrl-X A), define a layout with gdb's syntax (SPEC is WINDOW WEIGHT pairs, with {-horizontal \
		 ...} groups), or set a window's width. Windows: src, asm, vars, stack, threads, breaks, log, status, cmd.",
		"tui new-layout mine {-horizontal src 3 vars 1} 3 log 1 status 0 cmd 1"
	),
	cmd!(
		"layout",
		[],
		"tui",
		"layout src|asm|split|vars|debug|NAME|next|prev",
		"Switch the TUI layout, enabling the TUI if it is off.",
		"layout split"
	),
	cmd!(
		"focus",
		["fs"],
		"tui",
		"focus WINDOW|next|prev",
		"Move keyboard focus to a TUI window (also Ctrl-X O).",
		"focus src"
	),
	cmd!("refresh", [], "tui", "refresh", "Redraw the TUI (also Ctrl-L).", "refresh"),
	cmd!(
		"winheight",
		["wh"],
		"tui",
		"winheight WINDOW +N|-N|N",
		"Change a TUI window's height.",
		"winheight src +5"
	)
];

pub const NO_REPEAT: &[&str] = &[
	"break",
	"tbreak",
	"rbreak",
	"condition",
	"ignore",
	"hits",
	"dprintf",
	"commands",
	"watch",
	"catch",
	"delete",
	"disable",
	"enable",
	"call",
	"eval",
	"display",
	"undisplay",
	"explore",
	"keep",
	"attach",
	"detach",
	"launch",
	"kill",
	"reboot",
	"reconnect",
	"quit",
	"set",
	"source",
	"save",
	"define",
	"document",
	"alias",
	"add-auto-load-safe-path",
	"tui",
	"layout",
	"focus",
	"refresh",
	"winheight",
	"trace",
	"profile",
	"reload",
	"help",
	"apropos"
];

pub fn repeats(name: &str) -> bool {
	!NO_REPEAT.contains(&name)
}

pub const UNSUPPORTED: &[(&str, &str)] = &[
	("x", "BYOND has no addressable memory; try 'print' or 'disassemble'."),
	(
		"jump",
		"Jumping to another line is not supported: the debug server cannot move a proc's instruction pointer."
	),
	(
		"return",
		"Forcing a return is not supported by the debug server; use 'finish' to run until the frame returns."
	),
	(
		"signal",
		"BYOND worlds have no signals to send; runtime errors are caught with 'catch runtime'."
	),
	(
		"handle",
		"BYOND worlds have no signals; use 'catch runtime FILTER' to choose which runtime errors stop."
	),
	("reverse-step", "Reverse execution is not supported."),
	("reverse-next", "Reverse execution is not supported."),
	("reverse-continue", "Reverse execution is not supported."),
	("reverse-finish", "Reverse execution is not supported."),
	("rs", "Reverse execution is not supported."),
	("rn", "Reverse execution is not supported."),
	("rc", "Reverse execution is not supported."),
	("record", "Recording execution is not supported."),
	(
		"starti",
		"The debug server cannot stop a world before its first instruction; use 'launch', then 'catch reboot' and 'reboot'."
	),
	("hbreak", "There are no hardware breakpoints; use 'break'."),
	("rwatch", "Only change watches exist; use 'watch'."),
	("awatch", "Only change watches exist; use 'watch'."),
	(
		"core-file",
		"Core dumps and native debugging are out of scope; run gdb on the DreamDaemon process with the release symbols."
	),
	(
		"gcore",
		"Core dumps and native debugging are out of scope; run gdb on the DreamDaemon process with the release symbols."
	),
	(
		"generate-core-file",
		"Core dumps and native debugging are out of scope; run gdb on the DreamDaemon process with the release symbols."
	),
	("target", "The REPL attaches to local worlds only; use 'attach PID'."),
	("checkpoint", "Checkpoints are not supported."),
	("inferior", "A session debugs one world at a time; use 'attach PID' to switch."),
	("add-inferior", "A session debugs one world at a time; use 'attach PID' to switch."),
	("sharedlibrary", "BYOND worlds have no shared libraries to load symbols from."),
	(
		"symbol-file",
		"Symbols come from the world's .dmb and the project's .dme; pass --dme to choose the project."
	),
	(
		"file",
		"Symbols come from the world's .dmb and the project's .dme; pass --dme to choose the project, or 'launch WORLD.dmb'."
	),
	(
		"tty",
		"The world has no terminal of its own; world.log output is shown with 'set print output on' or 'log output'."
	),
	("shell", "Running shell commands is not supported in the REPL.")
];

pub const UNSUPPORTED_INFO: &[(&str, &str)] = &[
	(
		"registers",
		"BYOND has no registers; 'info frame' shows the proc and bytecode offset, and 'info locals' the variables."
	),
	(
		"all-registers",
		"BYOND has no registers; 'info frame' shows the proc and bytecode offset, and 'info locals' the variables."
	),
	("sharedlibrary", "BYOND worlds have no shared libraries."),
	("signals", "BYOND worlds have no signals; see 'help catch'."),
	("inferiors", "A session debugs one world at a time; see 'info world'.")
];

pub const INFO: &[(&str, &str)] = &[
	(
		"breakpoints",
		"Breakpoints, log points, watchpoints and catchpoints, with conditions, hit counts and commands."
	),
	("watchpoints", "Watchpoints only."),
	(
		"frame",
		"The selected frame: proc and definition, file and line, bytecode offset, src, usr, argument count and caller."
	),
	("locals", "The selected frame's locals, including . (the return value so far)."),
	("args", "The selected frame's arguments."),
	(
		"threads",
		"Every stack: the running one and sleeping or spawned procs, numbered for 'thread N'."
	),
	("display", "The expressions shown at every stop."),
	("source", "The current source file, project and whether the world has line information."),
	("line", "Which proc and bytecode offset a line belongs to."),
	("proc", "A proc's definitions, location and whether a hot reload changed it."),
	("types", "Type paths matching a pattern, from the project's .dme."),
	("functions", "Proc paths matching a pattern, from the project's .dme."),
	(
		"world",
		"Pid, .dmb, BYOND version, uptime, world.time, loads, last reload and pause state."
	)
];

pub const SETTINGS: &[&str] = &[
	"prompt",
	"print elements",
	"print characters",
	"print depth",
	"print frame-arguments",
	"print runtimes",
	"print output",
	"hold-max",
	"confirm",
	"pagination",
	"listsize",
	"style enabled",
	"style sources",
	"tui mouse",
	"tui border-kind",
	"tui compact-source",
	"log-size"
];

pub fn find(name: &str) -> Option<&'static Cmd> {
	if let Some(found) = COMMANDS.iter().find(|cmd| cmd.name == name || cmd.aliases.contains(&name)) {
		return Some(found);
	}
	let starting: Vec<&Cmd> = COMMANDS.iter().filter(|cmd| cmd.name.starts_with(name)).collect();
	match starting.as_slice() {
		[one] => Some(one),
		_ => None
	}
}

pub fn ambiguous(name: &str) -> Vec<&'static str> {
	COMMANDS.iter().filter(|cmd| cmd.name.starts_with(name)).map(|cmd| cmd.name).collect()
}

pub fn distance(a: &str, b: &str) -> usize {
	let b: Vec<char> = b.chars().collect();
	let mut row: Vec<usize> = (0..=b.len()).collect();
	for (i, ca) in a.chars().enumerate() {
		let mut previous = row[0];
		row[0] = i + 1;
		for j in 0..b.len() {
			let kept = row[j + 1];
			row[j + 1] = if ca == b[j] {
				previous
			} else {
				1 + previous.min(row[j]).min(row[j + 1])
			};
			previous = kept;
		}
	}
	row[b.len()]
}

pub fn nearest(name: &str) -> Option<&'static str> {
	COMMANDS
		.iter()
		.flat_map(|cmd| std::iter::once(cmd.name).chain(cmd.aliases.iter().copied().filter(|alias| alias.len() > 2)))
		.map(|candidate| {
			let typed = if subsequence(name, candidate) {
				candidate.len() - name.len()
			} else {
				distance(name, candidate)
			};
			(
				candidate.chars().next() != name.chars().next(),
				typed.min(distance(name, candidate)),
				candidate
			)
		})
		.filter(|(_, distance, candidate)| *distance <= if candidate.len() <= 4 { 1 } else { 2.max(candidate.len() / 3) })
		.min()
		.map(|(_, _, candidate)| find(candidate).map_or(candidate, |cmd| cmd.name))
}

fn subsequence(short: &str, long: &str) -> bool {
	let mut rest = long.chars();
	short.chars().all(|c| rest.any(|l| l == c))
}

pub fn wrap(text: &str, width: usize) -> Vec<String> {
	let mut lines = vec![];
	let mut line = String::new();
	for word in text.split_whitespace() {
		if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
			lines.push(std::mem::take(&mut line));
		}
		if !line.is_empty() {
			line.push(' ');
		}
		line.push_str(word);
	}
	if !line.is_empty() {
		lines.push(line);
	}
	lines
}

pub fn page(cmd: &Cmd) -> Vec<String> {
	let mut lines = vec![format!("Usage: {}", cmd.usage)];
	if !cmd.aliases.is_empty() {
		lines.push(format!("Aliases: {}", cmd.aliases.join(", ")));
	}
	lines.push(String::new());
	lines.extend(wrap(cmd.text, 78));
	lines.push(String::new());
	lines.push("Example:".to_owned());
	lines.extend(cmd.example.lines().map(|line| format!("  {}", line)));
	lines
}

#[cfg(test)]
mod tests {
	use super::{find, nearest, page, COMMANDS, GROUPS};

	#[test]
	fn gdb_abbreviations_find_their_commands() {
		for (short, name) in [
			("b", "break"),
			("c", "continue"),
			("n", "next"),
			("s", "step"),
			("bt", "backtrace"),
			("p", "print"),
			("f", "frame"),
			("up", "up"),
			("fin", "finish"),
			("si", "stepi"),
			("ni", "nexti"),
			("i", "info"),
			("disas", "disassemble"),
			("tb", "tbreak")
		] {
			assert_eq!(find(short).map(|cmd| cmd.name), Some(name), "{}", short);
		}
		assert_eq!(nearest("brek"), Some("break"));
		assert_eq!(nearest("contnue"), Some("continue"));
		assert_eq!(nearest("zzzzzz"), None);
		assert_eq!(nearest("prnt"), Some("print"));
	}

	#[test]
	fn every_command_has_help_with_an_example_in_a_known_group() {
		for cmd in COMMANDS {
			assert!(GROUPS.iter().any(|(group, _)| *group == cmd.group), "{}", cmd.name);
			assert!(!cmd.example.is_empty() && cmd.text.len() > 20, "{}", cmd.name);
			assert!(page(cmd).iter().all(|line| line.chars().count() <= 80), "{}", cmd.name);
		}
		let mut names: Vec<&str> = COMMANDS
			.iter()
			.flat_map(|cmd| std::iter::once(cmd.name).chain(cmd.aliases.iter().copied()))
			.collect();
		let count = names.len();
		names.sort_unstable();
		names.dedup();
		assert_eq!(names.len(), count, "a name or alias is used twice");
	}
}
