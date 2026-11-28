use std::path::{Path, PathBuf};

use auxtools_protocol::*;

use super::{
	breaks::Role,
	help::{self, Cmd, COMMANDS, GROUPS, INFO, SETTINGS, UNSUPPORTED, UNSUPPORTED_INFO},
	input::Completion,
	run::StepKind,
	FrameArguments, Repl, Tone
};
use crate::cli::{Failure, Result};

fn split_name(line: &str) -> (&str, &str) {
	let line = line.trim();
	let end = line
		.char_indices()
		.find(|(at, c)| !(c.is_alphanumeric() || *c == '-' || *c == '_') && !(*at == 0 && *c == '$'))
		.map_or(line.len(), |(at, _)| at);
	let end = if end == 0 { line.chars().next().map_or(0, char::len_utf8) } else { end };
	(&line[..end], &line[end..])
}

fn on_off(text: &str) -> std::result::Result<bool, String> {
	match text.trim() {
		"on" | "1" | "yes" | "enable" | "" => Ok(true),
		"off" | "0" | "no" | "disable" => Ok(false),
		other => Err(format!("\"on\" or \"off\" expected, not \"{}\".", other))
	}
}

const fn shown(on: bool) -> &'static str {
	if on {
		"on"
	} else {
		"off"
	}
}

impl Repl {
	pub fn run_line(&mut self, line: &str, from_user: bool) {
		let trimmed = line.trim();
		self.sourcing = usize::from(!from_user);
		if trimmed.is_empty() {
			if from_user {
				if let Some(again) = self.last_repeatable.clone() {
					self.run_command(&again, true);
				}
			}
			return;
		}
		if trimmed.starts_with('#') {
			return;
		}
		if from_user {
			self.paged.active = true;
		}
		self.run_command(trimmed, from_user);
		self.paged.active = false;
	}

	fn run_command(&mut self, line: &str, from_user: bool) {
		let result = self.dispatch(line, from_user);
		if let Err(Failure(code, why)) = result {
			if code != 0 {
				self.fail_with(code, &why);
			} else if !why.is_empty() {
				self.say(&why);
			}
		}
		if !from_user {
			self.tui_refresh();
		}
	}

	fn dispatch(&mut self, line: &str, from_user: bool) -> Result<()> {
		let (name, args) = split_name(line);
		let args = args.trim_start();
		if let Some(expansion) = self.aliases.get(name).cloned() {
			return self.dispatch(&format!("{} {}", expansion, args), from_user);
		}
		if let Some((lines, _)) = self.user_commands.get(name).cloned() {
			let words = super::session::shell_words(args);
			let mut body = vec![];
			for line in lines {
				let mut text = line.replace("$argc", &words.len().to_string());
				for (i, word) in words.iter().enumerate().rev() {
					text = text.replace(&format!("$arg{}", i), word);
				}
				body.push(text);
			}
			for (at, line) in body.into_iter().enumerate() {
				self.pending.insert(at, line);
			}
			return Ok(());
		}
		let cmd = match help::find(name) {
			Some(cmd) if !UNSUPPORTED.iter().any(|(word, _)| *word == name) => cmd,
			_ => {
				if let Some((_, why)) = UNSUPPORTED.iter().find(|(word, _)| *word == name) {
					return Err((*why).into());
				}
				if let Some(rest) = name.strip_prefix("reverse-") {
					let _ = rest;
					return Err("Reverse execution is not supported.".into());
				}
				let several = help::ambiguous(name);
				if several.len() > 1 {
					return Err(format!("Ambiguous command \"{}\": {}.", name, several.join(", ")).into());
				}
				return Err(match help::nearest(name) {
					Some(near) => format!("Undefined command: \"{}\".  Did you mean \"{}\"?", name, near),
					None => format!("Undefined command: \"{}\".  Try \"help\".", name)
				}
				.into());
			}
		};
		if from_user {
			self.last_repeatable = help::repeats(cmd.name).then(|| if cmd.name == "list" { "list".to_owned() } else { line.to_owned() });
		}
		self.execute(cmd, args)
	}

	fn execute(&mut self, cmd: &'static Cmd, args: &str) -> Result<()> {
		match cmd.name {
			"break" => self.cmd_break(args, Role::Break),
			"tbreak" => self.cmd_break(args, Role::Temporary),
			"rbreak" => self.cmd_rbreak(args),
			"condition" => self.cmd_condition(args),
			"ignore" => self.cmd_ignore(args),
			"hits" => self.cmd_hits(args),
			"dprintf" => self.cmd_dprintf(args),
			"commands" => self.cmd_commands(args),
			"watch" => self.cmd_watch(args),
			"catch" => self.cmd_catch(args),
			"delete" => self.cmd_delete(args),
			"disable" => self.cmd_enable(args, false),
			"enable" => self.cmd_enable(args, true),
			"continue" => self.cmd_continue(args),
			"next" => self.cmd_step(args, StepKind::Over),
			"step" => self.cmd_step(args, StepKind::Into),
			"stepi" => self.cmd_step(args, StepKind::IntoInstruction),
			"nexti" => self.cmd_step(args, StepKind::OverInstruction),
			"finish" => self.cmd_finish(),
			"until" => self.cmd_until(args, false),
			"advance" => self.cmd_until(args, true),
			"interrupt" => self.cmd_interrupt(),
			"backtrace" => self.cmd_backtrace(args),
			"frame" => self.cmd_frame(args, 0),
			"up" => self.cmd_frame(args, 1),
			"down" => self.cmd_frame(args, -1),
			"thread" => self.cmd_thread(args),
			"print" => self.cmd_print(args, false),
			"call" => self.cmd_print(args, true),
			"eval" => self.cmd_eval(args),
			"display" => self.cmd_display(args),
			"undisplay" => self.cmd_undisplay(args),
			"explore" => self.cmd_explore(args),
			"ptype" => self.cmd_ptype(args),
			"whatis" => self.cmd_whatis(args),
			"keep" => self.cmd_keep(args),
			"list" => {
				if args.trim() == "worlds" {
					self.list_worlds();
					return Ok(());
				}
				self.cmd_list(args)
			}
			"disassemble" => self.cmd_disassemble(args),
			"info" => self.cmd_info(args),
			"attach" => match args.trim() {
				"" => self.attach_only_world(),
				pid => self.attach(pid.parse().map_err(|_| format!("Invalid process ID \"{}\".", pid))?)
			},
			"detach" => {
				if self.attached.is_none() {
					return Err("No world attached.".into());
				}
				self.leave_world(false)
			}
			"launch" => self.launch(args, false),
			"kill" => self.kill(),
			"reboot" => self.cmd_reboot(),
			"reconnect" => self.cmd_reconnect(),
			"worlds" => {
				self.list_worlds();
				Ok(())
			}
			"log" => self.cmd_log(args),
			"trace" => self.cmd_trace(args),
			"profile" => self.cmd_profile(args),
			"reload" => self.cmd_reload(args),
			"quit" => self.cmd_quit(args),
			"help" => self.cmd_help(args),
			"apropos" => self.cmd_apropos(args),
			"set" => self.cmd_set(args),
			"show" => self.cmd_show(args),
			"source" => {
				let file = args.trim();
				if file.is_empty() {
					return Err("source needs a file.".into());
				}
				let path = expand_home(file);
				if !path.is_file() {
					return Err(format!("{}: No such file.", file).into());
				}
				self.source_file(&path, false);
				Ok(())
			}
			"save" => {
				let (what, file) = args.trim().split_once(char::is_whitespace).unwrap_or((args.trim(), ""));
				match what {
					"breakpoints" | "b" | "break" => self.save_breakpoints(file),
					"tui-layouts" => self.tui_save_layouts(file.trim()),
					_ => Err("Usage: save breakpoints FILE | save tui-layouts FILE".into())
				}
			}
			"define" => self.cmd_define(args),
			"document" => self.cmd_document(args),
			"alias" => {
				let (name, expansion) = args.split_once('=').ok_or("Usage: alias NAME = COMMAND")?;
				let (name, expansion) = (name.trim(), expansion.trim());
				if name.is_empty() || expansion.is_empty() || name.contains(char::is_whitespace) {
					return Err("Usage: alias NAME = COMMAND".into());
				}
				if help::COMMANDS.iter().any(|cmd| cmd.name == name) {
					return Err(format!("Alias {} would hide the built-in command; choose another name.", name).into());
				}
				self.aliases.insert(name.to_owned(), expansion.to_owned());
				Ok(())
			}
			"add-auto-load-safe-path" => {
				let dir = args.trim();
				if dir.is_empty() {
					return Err("Usage: add-auto-load-safe-path DIR".into());
				}
				self.safe_paths.push(expand_home(dir));
				Ok(())
			}
			"echo" => {
				let text = args.replace("\\n", "\n");
				let text = text.strip_suffix('\n').unwrap_or(&text).to_owned();
				self.say(&text);
				Ok(())
			}
			"tui" => self.cmd_tui(args),
			"layout" => self.cmd_layout(args),
			"focus" => self.cmd_focus(args),
			"refresh" => {
				self.tui_redraw();
				Ok(())
			}
			"winheight" => self.cmd_winheight(args),
			other => Err(format!("{} is not implemented.", other).into())
		}
	}

	fn cmd_quit(&mut self, args: &str) -> Result<()> {
		let code = match args.trim() {
			"" => 0,
			n => n.parse().map_err(|_| format!("Invalid exit code \"{}\".", n))?
		};
		match self.leave_world(true) {
			Ok(()) => {
				self.quitting = Some(code);
				Ok(())
			}
			Err(Failure(0, _)) => Ok(()),
			Err(e) => {
				self.quitting = Some(code.max(1));
				Err(e)
			}
		}
	}

	fn cmd_info(&mut self, args: &str) -> Result<()> {
		let (what, rest) = args.trim().split_once(char::is_whitespace).unwrap_or((args.trim(), ""));
		if what.is_empty() {
			self.say("\"info\" must be followed by the name of an info command.\nList of info subcommands:\n");
			for (name, text) in INFO {
				self.say(&format!("info {} -- {}", name, text));
			}
			return Ok(());
		}
		if let Some((_, why)) = UNSUPPORTED_INFO
			.iter()
			.find(|(name, _)| name.starts_with(what) && what.len() >= 3 || *name == what)
		{
			return Err((*why).into());
		}
		let name = match what {
			"b" | "br" | "break" => "breakpoints",
			"f" => "frame",
			"s" => "stack",
			"w" | "wat" => "watchpoints",
			"r" | "reg" => return Err(UNSUPPORTED_INFO[0].1.into()),
			_ => {
				let found: Vec<&str> = INFO.iter().map(|(name, _)| *name).filter(|name| name.starts_with(what)).collect();
				match found.as_slice() {
					[one] => one,
					[] if what == "stack" => "stack",
					[] => return Err(format!("Undefined info command: \"{}\".  Try \"help info\".", what).into()),
					several => return Err(format!("Ambiguous info command \"{}\": {}.", what, several.join(", ")).into())
				}
			}
		};
		match name {
			"breakpoints" | "watchpoints" => self.info_breakpoints(rest),
			"frame" => self.info_frame(),
			"stack" => self.cmd_backtrace(rest),
			"locals" => self.info_vars(false),
			"args" => self.info_vars(true),
			"threads" => self.info_threads(),
			"display" => {
				self.info_display();
				Ok(())
			}
			"source" => self.info_source(),
			"line" => self.info_line(rest),
			"proc" => self.info_proc(rest),
			"types" => {
				let found = self.symbols.types(rest.trim())?;
				self.say(&format!("All types matching \"{}\":", rest.trim()));
				for path in found.iter().take(2000) {
					self.say(path);
				}
				if found.len() > 2000 {
					self.say(&format!("… ({} more)", found.len() - 2000));
				}
				Ok(())
			}
			"functions" => {
				let found = self.symbols.functions(rest.trim())?;
				self.say(&format!("All procs matching \"{}\":", rest.trim()));
				for path in found.iter().take(2000) {
					self.say(path);
				}
				if found.len() > 2000 {
					self.say(&format!("… ({} more)", found.len() - 2000));
				}
				Ok(())
			}
			"world" => self.info_world(),
			_ => Ok(())
		}
	}

	fn cmd_help(&mut self, args: &str) -> Result<()> {
		let args = args.trim();
		if args.is_empty() {
			self.say("List of command groups:\n");
			for (group, text) in GROUPS {
				self.say(&format!("{} -- {}", self.paint(Tone::Title, group), text));
			}
			self.say("\nType \"help\" followed by a group name for its commands, or by a command name for its documentation.");
			self.say("Type \"apropos WORD\" to search the help. Expressions are DM; locations are FILE:LINE or /type/proc/name.");
			return Ok(());
		}
		if let Some((group, text)) = GROUPS.iter().find(|(group, _)| *group == args) {
			self.say(&format!("{}.\n", text));
			for cmd in COMMANDS.iter().filter(|cmd| cmd.group == *group) {
				let first = help::wrap(cmd.text, 60).into_iter().next().unwrap_or_default();
				self.say(&format!(
					"{} -- {}",
					cmd.name,
					first.split(". ").next().unwrap_or(&first).trim_end_matches('.')
				));
			}
			return Ok(());
		}
		if let Some((_, text)) = self.user_commands.get(args) {
			let text = if text.is_empty() { "User-defined.".to_owned() } else { text.clone() };
			self.say(&text);
			return Ok(());
		}
		if let Some((_, why)) = UNSUPPORTED.iter().find(|(word, _)| *word == args) {
			self.say(&format!("{} is not supported: {}", args, why));
			return Ok(());
		}
		let first = args.split_whitespace().next().unwrap_or(args);
		let cmd = help::find(first).ok_or_else(|| match help::nearest(first) {
			Some(near) => format!("Undefined command: \"{}\".  Did you mean \"{}\"?", first, near),
			None => format!("Undefined command: \"{}\".  Try \"help\".", first)
		})?;
		for line in help::page(cmd) {
			self.say(&line);
		}
		if cmd.name == "info" {
			self.say("");
			for (name, text) in INFO {
				self.say(&format!("info {} -- {}", name, text));
			}
		}
		Ok(())
	}

	fn cmd_apropos(&mut self, args: &str) -> Result<()> {
		let word = args.trim().to_lowercase();
		if word.is_empty() {
			return Err("REGEXP string is empty".into());
		}
		let mut any = false;
		for cmd in COMMANDS {
			if cmd.name.contains(&word) || cmd.text.to_lowercase().contains(&word) || cmd.usage.to_lowercase().contains(&word) {
				any = true;
				let first = cmd.text.split(". ").next().unwrap_or(cmd.text).trim_end_matches('.');
				self.say(&format!("{} -- {}", cmd.name, first));
			}
		}
		if !any {
			self.say(&format!("Nothing in the help mentions \"{}\".", word));
		}
		Ok(())
	}

	fn cmd_set(&mut self, args: &str) -> Result<()> {
		let args = args.trim();
		if let Some(rest) = args.strip_prefix("var ").or_else(|| args.strip_prefix("variable ")) {
			return self.cmd_set_var(rest);
		}
		if let Some(rest) = args.strip_prefix('$') {
			let (name, value) = super::data::assignment(rest).ok_or("Usage: set $NAME = EXPR")?;
			return self.cmd_set_convenience(name, value);
		}
		let words: Vec<&str> = args.split_whitespace().collect();
		let (setting, value) = match words.as_slice() {
			["print" | "p", what, rest @ ..] => (format!("print {}", what), rest.join(" ")),
			["style", what, rest @ ..] => (format!("style {}", what), rest.join(" ")),
			["tui", what, rest @ ..] => (format!("tui {}", what), rest.join(" ")),
			[name, rest @ ..] => ((*name).to_owned(), rest.join(" ")),
			[] => return Err("Argument required (expression to compute).".into())
		};
		let number = |value: &str| value.trim().parse::<usize>().map_err(|_| format!("Invalid number \"{}\".", value.trim()));
		match setting.as_str() {
			"prompt" => {
				let value = args.strip_prefix("prompt").unwrap_or("").trim().trim_matches('"');
				self.settings.prompt = (!value.is_empty()).then(|| value.trim_end().to_owned());
			}
			"print elements" => self.settings.elements = if value == "unlimited" { usize::MAX } else { number(&value)? },
			"print characters" => self.settings.characters = if value == "unlimited" { usize::MAX } else { number(&value)? },
			"print depth" => self.settings.depth = number(&value)? as u32,
			"print frame-arguments" => {
				self.settings.frame_arguments = match value.trim() {
					"none" => FrameArguments::None,
					"scalars" => FrameArguments::Scalars,
					"all" => FrameArguments::All,
					other => return Err(format!("Undefined item: \"{}\" (expected none, scalars or all).", other).into())
				}
			}
			"print runtimes" => {
				self.settings.runtimes = on_off(&value)?;
				let _ = self.follow_journal();
			}
			"print output" => {
				self.settings.output = on_off(&value)?;
				let _ = self.follow_journal();
			}
			"hold-max" => {
				let seconds = match value.trim() {
					"off" | "0" => 0.0,
					text => match text.parse::<f64>() {
						Ok(seconds) if seconds.is_finite() && seconds > 0.0 => seconds,
						_ => return Err("hold-max is a positive number of seconds, or off. An unlimited hold could strand a shared world.".into())
					}
				};
				self.settings.hold_max = seconds;
				if self.attached.is_some() {
					let limit = if seconds > 0.0 { Some(seconds) } else { None };
					self.ask(Request::HoldMax { seconds: limit })?;
				}
			}
			"confirm" => self.settings.confirm = on_off(&value)?,
			"pagination" | "height" => {
				self.settings.pagination = if setting == "height" {
					value.trim() != "0" && value.trim() != "unlimited"
				} else {
					on_off(&value)?
				}
			}
			"listsize" => self.settings.listsize = number(&value)? as u32,
			"style enabled" => {
				self.settings.style = on_off(&value)?;
				self.tui_refresh();
			}
			"style sources" => {
				self.settings.sources = on_off(&value)?;
				self.tui_refresh();
			}
			"tui mouse" => {
				self.settings.mouse = on_off(&value)?;
				self.tui_redraw();
			}
			"tui border-kind" => {
				self.settings.border = super::tui::Border::parse(value.trim())?;
				self.tui_redraw();
			}
			"tui compact-source" => {
				self.settings.compact_source = on_off(&value)?;
				self.tui_redraw();
			}
			"log-size" => self.settings.log_lines = number(&value)?,
			"auto-load" | "width" | "logging" | "verbose" | "history" | "disassembly-flavor" | "language" => {
				return Err(format!("\"set {}\" has no effect in the auxtools REPL.", setting).into())
			}
			_ if args.contains('=') => return self.cmd_set_var(args),
			_ => return Err(format!("Undefined set command: \"{}\".  Try \"help set\".", setting).into())
		}
		Ok(())
	}

	fn setting_text(&self, setting: &str) -> Option<String> {
		let s = &self.settings;
		let limit = |n: usize| if n == usize::MAX { "unlimited".to_owned() } else { n.to_string() };
		Some(match setting {
			"prompt" => format!("Gdb's prompt is \"{}\".", self.prompt_text()).replacen("Gdb's", "The", 1),
			"print elements" => format!("Limit on list elements to print is {}.", limit(s.elements)),
			"print characters" => format!("Limit on text characters to print is {}.", limit(s.characters)),
			"print depth" => format!("Lists and objects print {} level(s) deep.", s.depth),
			"print frame-arguments" => format!("Printing of frame arguments is \"{:?}\".", s.frame_arguments).to_lowercase(),
			"print runtimes" => format!("Printing of runtime errors that do not stop the world is {}.", shown(s.runtimes)),
			"print output" => format!("Printing of world.log output is {}.", shown(s.output)),
			"hold-max" => match s.hold_max {
				h if h > 0.0 => format!("A pause this session holds ends {}s after its last debugger disconnects.", h),
				_ => "This session does not hold pauses: the world resumes when no debugger is attached.".to_owned()
			},
			"confirm" => format!("Whether to confirm potentially dangerous operations is {}.", shown(s.confirm)),
			"pagination" => format!("State of pagination is {}.", shown(s.pagination)),
			"listsize" => format!("Number of source lines to list is {}.", s.listsize),
			"style enabled" => format!("CLI output styling is {}.", shown(s.style && self.color)),
			"style sources" => format!("Source code styling is {}.", shown(s.sources && s.style && self.color)),
			"tui mouse" => format!("Mouse support in the TUI is {}.", shown(s.mouse)),
			"tui border-kind" => format!("The TUI border kind is \"{}\".", s.border.name()),
			"tui compact-source" => format!("Compact source in the TUI is {}.", shown(s.compact_source)),
			"log-size" => format!("The TUI log window keeps {} lines.", s.log_lines),
			_ => return None
		})
	}

	fn cmd_show(&mut self, args: &str) -> Result<()> {
		let args = args.trim();
		match args {
			"" => {
				for setting in SETTINGS {
					if let Some(text) = self.setting_text(setting) {
						self.say(&format!("{}: {}", setting, text));
					}
				}
				Ok(())
			}
			"values" | "convenience" | "conv" => {
				self.show_values();
				Ok(())
			}
			"version" => {
				self.say(&format!("auxtools {} (protocol {}) REPL", env!("CARGO_PKG_VERSION"), PROTOCOL_VERSION));
				Ok(())
			}
			"aliases" | "user" => {
				let mut lines: Vec<String> = self.aliases.iter().map(|(name, to)| format!("alias {} = {}", name, to)).collect();
				for (name, (body, _)) in &self.user_commands {
					lines.push(format!("define {}\n  {}\nend", name, body.join("\n  ")));
				}
				lines.sort();
				for line in lines {
					self.say(&line);
				}
				Ok(())
			}
			_ => {
				let setting = args.split_whitespace().collect::<Vec<_>>().join(" ");
				let setting = if setting == "p" { "print".to_owned() } else { setting };
				match self.setting_text(&setting) {
					Some(text) => {
						self.say(&text);
						Ok(())
					}
					None => Err(format!("Undefined show command: \"{}\".  Try \"help show\".", setting).into())
				}
			}
		}
	}

	fn cmd_define(&mut self, args: &str) -> Result<()> {
		let name = args.trim();
		if name.is_empty() || name.contains(char::is_whitespace) {
			return Err("Usage: define NAME".into());
		}
		if help::find(name).is_some_and(|cmd| cmd.name == name || cmd.aliases.contains(&name)) {
			return Err(format!("\"{}\" is a built-in command; choose another name.", name).into());
		}
		if self.sourcing == 0 && !self.batch {
			self.say(&format!(
				"Type commands for definition of \"{}\".\nEnd with a line saying just \"end\".",
				name
			));
		}
		let lines = self.read_block(">");
		let documented = self.user_commands.get(name).map(|(_, text)| text.clone()).unwrap_or_default();
		self.user_commands.insert(name.to_owned(), (lines, documented));
		Ok(())
	}

	fn cmd_document(&mut self, args: &str) -> Result<()> {
		let name = args.trim();
		if !self.user_commands.contains_key(name) {
			return Err(format!("Undefined command: \"{}\".", name).into());
		}
		let lines = self.read_block(">");
		if let Some(entry) = self.user_commands.get_mut(name) {
			entry.1 = lines.join("\n");
		}
		Ok(())
	}

	pub fn source_file(&mut self, path: &Path, quiet: bool) {
		let Ok(text) = std::fs::read_to_string(path) else {
			if !quiet {
				self.fail(&format!("{}: cannot be read.", path.display()));
			}
			return;
		};
		let lines: Vec<String> = text.lines().map(str::to_owned).collect();
		let mut joined = vec![];
		let mut current = String::new();
		for line in lines {
			current.push_str(&line);
			if super::input::continues(&current) {
				if current.ends_with('\\') {
					current.pop();
				}
				current.push(' ');
				continue;
			}
			joined.push(std::mem::take(&mut current));
		}
		if !current.is_empty() {
			joined.push(current);
		}
		for (at, line) in joined.into_iter().enumerate() {
			self.pending.insert(at, line);
		}
		if quiet {
			while let Some(line) = self.pending.pop_front() {
				self.run_line(&line, false);
			}
		}
	}

	pub fn queue_file(&mut self, path: &Path) {
		match std::fs::read_to_string(path) {
			Ok(text) => self.pending.extend(text.lines().map(str::to_owned)),
			Err(e) => self.fail(&format!("{}: {}", path.display(), e))
		}
	}

	pub fn source_trusted_project_file(&mut self) {
		let Some(root) = self.root() else {
			return;
		};
		let rc = root.join(".auxtoolsrc");
		if !rc.is_file() {
			return;
		}
		let root = root.canonicalize().unwrap_or(root);
		let trusted = self
			.safe_paths
			.iter()
			.any(|dir| dir.canonicalize().is_ok_and(|dir| root.starts_with(dir)) || dir.as_os_str() == "/");
		if trusted {
			self.source_file(&rc, true);
		} else {
			let text = format!(
				"Not running {}: its directory is not trusted. To allow it, add 'add-auto-load-safe-path {}' to {}.",
				rc.display(),
				root.display(),
				super::config_dir().map_or_else(|| "~/.config/auxtools/replrc".to_owned(), |dir| dir.join("replrc").display().to_string())
			);
			self.say(&self.paint(Tone::Note, &text));
		}
	}

	pub fn complete(&mut self, line: &str, pos: usize) -> Vec<Completion> {
		let before = &line[..pos.min(line.len())];
		let word_start = before.rfind(|c: char| c.is_whitespace() || c == ',').map_or(0, |at| at + 1);
		let word = &before[word_start..];
		let first = before.trim_start();
		if !first.contains(char::is_whitespace) && word_start == before.len() - first.len() {
			let mut names: Vec<&str> = COMMANDS.iter().map(|cmd| cmd.name).filter(|name| name.starts_with(word)).collect();
			let mut extra: Vec<String> = self
				.user_commands
				.keys()
				.chain(self.aliases.keys())
				.filter(|n| n.starts_with(word))
				.cloned()
				.collect();
			names.sort_unstable();
			extra.sort();
			return names
				.into_iter()
				.map(str::to_owned)
				.chain(extra)
				.map(|text| Completion {
					start: word_start,
					text,
					space: true
				})
				.collect();
		}
		let (name, rest) = split_name(first);
		let command = help::find(name).map(|cmd| cmd.name).unwrap_or(name);
		let simple = |items: Vec<String>| -> Vec<Completion> {
			items
				.into_iter()
				.filter(|item| item.starts_with(word))
				.map(|text| Completion {
					start: word_start,
					text,
					space: true
				})
				.collect()
		};
		let argument_index = rest.split_whitespace().count() - usize::from(!before.ends_with(char::is_whitespace) && !rest.trim().is_empty());
		match command {
			"info" if argument_index == 0 => return simple(INFO.iter().map(|(n, _)| (*n).to_owned()).collect()),
			"help" => {
				let mut items: Vec<String> = COMMANDS.iter().map(|c| c.name.to_owned()).collect();
				items.extend(GROUPS.iter().map(|(g, _)| (*g).to_owned()));
				return simple(items);
			}
			"set" | "show" if argument_index <= 1 => {
				let mut items: Vec<String> = SETTINGS.iter().flat_map(|s| s.split(' ').map(str::to_owned)).collect();
				items.extend(["var", "values", "version"].map(str::to_owned));
				items.sort();
				items.dedup();
				return simple(items);
			}
			"catch" if argument_index == 0 => return simple(["runtime", "reboot", "reload"].map(str::to_owned).to_vec()),
			"layout" => return simple(self.tui_layout_names()),
			"focus" | "winheight" => {
				return simple(
					["src", "asm", "vars", "stack", "threads", "breaks", "log", "cmd", "next", "prev"]
						.map(str::to_owned)
						.to_vec()
				)
			}
			"tui" if argument_index == 0 => return simple(["enable", "disable", "new-layout", "window"].map(str::to_owned).to_vec()),
			"delete" | "disable" | "enable" | "condition" | "ignore" | "hits" | "commands" => {
				return simple(
					self.breaks
						.list
						.iter()
						.filter(|b| b.role != Role::Internal)
						.map(|b| b.number.to_string())
						.chain(["once".to_owned()].into_iter().filter(|_| command == "enable"))
						.collect()
				)
			}
			"undisplay" => return simple(self.displays.list.iter().map(|d| d.number.to_string()).collect()),
			_ => {}
		}
		if let Some(at) = word.rfind('$') {
			let mut names: Vec<String> = (1..=self.history.entries.len()).map(|n| format!("${}", n)).collect();
			names.extend(self.history.convenience.keys().map(|name| format!("${}", name)));
			let partial = &word[at..];
			return names
				.into_iter()
				.filter(|name| name.starts_with(partial))
				.map(|text| Completion {
					start: word_start + at,
					text,
					space: false
				})
				.collect();
		}
		let locates = matches!(
			command,
			"break" | "tbreak" | "rbreak" | "dprintf" | "list" | "until" | "advance" | "trace" | "disassemble" | "source" | "launch" | "profile"
		) || (command == "info" && matches!(rest.split_whitespace().next(), Some("line" | "proc" | "types" | "functions")));
		if word.starts_with('/') && !word.contains(['.', '(', '[']) {
			return self
				.symbols
				.starting(word)
				.into_iter()
				.map(|text| Completion {
					start: word_start,
					space: !text.ends_with('/'),
					text
				})
				.collect();
		}
		if locates && !word.contains(':') {
			return self.complete_file(word, word_start);
		}
		self.complete_expression(before, word_start)
	}

	fn complete_file(&mut self, word: &str, word_start: usize) -> Vec<Completion> {
		let root = self.root().unwrap_or_else(|| PathBuf::from("."));
		let (dir, prefix) = match word.rfind('/') {
			Some(at) => (&word[..=at], &word[at + 1..]),
			None => ("", word)
		};
		let Ok(entries) = std::fs::read_dir(root.join(dir)) else {
			return vec![];
		};
		let mut found: Vec<Completion> = entries
			.filter_map(|entry| entry.ok())
			.filter_map(|entry| {
				let name = entry.file_name().to_string_lossy().into_owned();
				let is_dir = entry.file_type().ok()?.is_dir();
				(name.starts_with(prefix)
					&& !name.starts_with('.')
					&& (is_dir || name.ends_with(".dm") || name.ends_with(".dme") || name.ends_with(".dmb")))
				.then(|| Completion {
					start: word_start,
					text: format!(
						"{}{}{}",
						dir,
						name,
						if is_dir {
							"/"
						} else if name.ends_with(".dm") {
							":"
						} else {
							""
						}
					),
					space: false
				})
			})
			.collect();
		found.sort_by(|a, b| a.text.cmp(&b.text));
		found.truncate(200);
		found
	}

	fn complete_expression(&mut self, before: &str, _word_start: usize) -> Vec<Completion> {
		if self.attached.is_none() {
			return vec![];
		}
		let start = before
			.rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.' || c == ':' || c == '$' || c == '[' || c == ']' || c == '"'))
			.map_or(0, |at| at + 1);
		let expression = &before[start..];
		let (base, prefix, prefix_start) = match expression.rfind(['.', ':']) {
			Some(at) => (Some(&expression[..at]), &expression[at + 1..], start + at + 1),
			None => (None, expression, start)
		};
		let base = match base.map(|base| self.substitute(base)) {
			Some(Ok(base)) => Some(base),
			Some(Err(_)) => return vec![],
			None => None
		};
		let frame_id = self.selected_frame_id_if_paused();
		let Ok(Response::Complete(found)) = self.ask(Request::Complete {
			frame_id,
			base,
			prefix: prefix.to_owned()
		}) else {
			return vec![];
		};
		found
			.into_iter()
			.map(|completion| Completion {
				start: prefix_start,
				text: if completion.proc {
					format!("{}(", completion.name)
				} else {
					completion.name
				},
				space: false
			})
			.collect()
	}
}

pub fn expand_home(path: &str) -> PathBuf {
	match path.strip_prefix("~/") {
		Some(rest) => std::env::var_os("HOME").map_or_else(|| PathBuf::from(path), |home| PathBuf::from(home).join(rest)),
		None => PathBuf::from(path)
	}
}

#[cfg(test)]
mod tests {
	use super::split_name;

	#[test]
	fn a_command_name_ends_where_its_arguments_start() {
		assert_eq!(split_name("p/x 255"), ("p", "/x 255"));
		assert_eq!(split_name("c&"), ("c", "&"));
		assert_eq!(split_name("break code/a.dm:3"), ("break", " code/a.dm:3"));
		assert_eq!(split_name("tui new-layout x"), ("tui", " new-layout x"));
		assert_eq!(split_name("add-auto-load-safe-path /x"), ("add-auto-load-safe-path", " /x"));
	}
}
