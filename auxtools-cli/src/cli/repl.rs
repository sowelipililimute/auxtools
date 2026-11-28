mod breaks;
mod commands;
mod data;
mod help;
mod highlight;
mod input;
mod run;
mod session;
mod source;
mod stack;
mod symbols;
mod tui;
mod values;
mod world;

use std::{
	collections::{HashMap, VecDeque},
	io::{IsTerminal, Write},
	path::PathBuf,
	sync::mpsc::{self, Receiver, RecvTimeoutError},
	time::{Duration, Instant}
};

use auxtools_protocol::*;

use self::{
	breaks::Breaks,
	data::{Displays, History},
	input::{Input, Reader},
	session::Attached,
	source::Sources
};
use super::{args, Failure, Result, World};

pub const PROMPT_NAME: &str = "aux";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameArguments {
	None,
	Scalars,
	All
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
	Place,
	Value,
	Error,
	Note,
	Dim,
	Title
}

pub struct Settings {
	pub prompt: Option<String>,
	pub elements: usize,
	pub characters: usize,
	pub depth: u32,
	pub frame_arguments: FrameArguments,
	pub runtimes: bool,
	pub output: bool,
	pub hold_max: f64,
	pub confirm: bool,
	pub pagination: bool,
	pub listsize: u32,
	pub style: bool,
	pub sources: bool,
	pub mouse: bool,
	pub border: tui::Border,
	pub compact_source: bool,
	pub log_lines: usize
}

impl Default for Settings {
	fn default() -> Self {
		Self {
			prompt: None,
			elements: 50,
			characters: 200,
			depth: 1,
			frame_arguments: FrameArguments::All,
			runtimes: false,
			output: false,
			hold_max: 60.0,
			confirm: true,
			pagination: true,
			listsize: 10,
			style: true,
			sources: true,
			mouse: true,
			border: tui::Border::Acs,
			compact_source: false,
			log_lines: 5000
		}
	}
}

pub struct Launching {
	pub dme: Option<PathBuf>,
	pub defines: Vec<String>,
	pub port: Option<u16>,
	pub byond: Option<PathBuf>,
	pub args: Option<Vec<String>>
}

pub struct Repl {
	inbox: mpsc::Sender<Input>,
	inputs: Receiver<Input>,
	deferred: VecDeque<Input>,
	reader: Reader,
	asked: u32,
	screen: Option<Box<tui::Tui>>,
	color: bool,
	pub settings: Settings,
	attached: Option<Attached>,
	generation: u64,
	breaks: Breaks,
	history: History,
	displays: Displays,
	sources: Sources,
	symbols: symbols::Symbols,
	user_commands: HashMap<String, (Vec<String>, String)>,
	aliases: HashMap<String, String>,
	pending: VecDeque<String>,
	last_repeatable: Option<String>,
	launched: Vec<u32>,
	launching: Launching,
	patience: Duration,
	batch: bool,
	timeout: Option<Duration>,
	quitting: Option<i32>,
	failed: Option<i32>,
	paged: Paging,
	sourcing: usize,
	burst: Burst,
	stop_serial: u64,
	spawn_waiting: Option<u64>,
	spawn_result: Option<Result<SpawnedValue>>,
	foreground_done: bool,
	reload_seen: Option<JournalEntry>,
	safe_paths: Vec<PathBuf>,
	tui_custom: Option<Vec<(String, tui::layout::Node)>>
}

#[derive(Default)]
struct Paging {
	lines: usize,
	quiet: bool,
	active: bool
}

#[derive(Default)]
struct Burst {
	second: Option<Instant>,
	shown: usize,
	hidden: usize,
	from: std::collections::BTreeSet<String>
}

const BURST: usize = 5;

pub fn run(args: &args::Repl, pid: Option<u32>, response_timeout: Option<Duration>, replaces_args: bool) -> Result<()> {
	if args.paused {
		return Err(
			"--paused is not supported: the debug server cannot stop a world before its code runs. Launch it, then use 'catch reboot' and 'reboot' \
			 to stop as soon as the rebooted world accepts the debugger."
				.into()
		);
	}
	if pid.is_some() && args.dmb.is_some() {
		return Err("--pid and DMB cannot be used together: give a world to attach to or one to launch, not both.".into());
	}
	if args.tui && !std::io::stdout().is_terminal() {
		return Err("--tui needs a terminal on stdout".into());
	}
	let (inbox, inputs) = mpsc::channel();
	input::watch_interrupts(inbox.clone());
	let history = (!args.batch).then(history_file).flatten();
	let reader = Reader::start(inbox.clone(), history);
	let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty());
	let mut repl = Repl {
		inbox,
		inputs,
		deferred: VecDeque::new(),
		reader,
		asked: 0,
		screen: None,
		color,
		settings: Settings::default(),
		attached: None,
		generation: 0,
		breaks: Breaks::default(),
		history: History::default(),
		displays: Displays::default(),
		sources: Sources::default(),
		symbols: symbols::Symbols::default(),
		user_commands: HashMap::new(),
		aliases: HashMap::new(),
		pending: VecDeque::new(),
		last_repeatable: None,
		launched: vec![],
		launching: Launching {
			dme: args.dme.clone(),
			defines: args.defines.clone(),
			port: args.port,
			byond: args.byond.clone(),
			args: replaces_args.then(|| args.args.clone())
		},
		patience: response_timeout.unwrap_or(args::DEFAULT_RESPONSE_TIMEOUT),
		batch: args.batch,
		timeout: args.timeout,
		quitting: None,
		failed: None,
		paged: Paging::default(),
		sourcing: 0,
		burst: Burst::default(),
		stop_serial: 0,
		spawn_waiting: None,
		spawn_result: None,
		foreground_done: false,
		reload_seen: None,
		safe_paths: vec![],
		tui_custom: None
	};
	if !repl.reader.interactive {
		repl.settings.pagination = false;
	}
	repl.start(args, pid)
}

fn history_file() -> Option<PathBuf> {
	let base = if cfg!(windows) {
		std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
	} else {
		std::env::var_os("XDG_STATE_HOME")
			.filter(|dir| !dir.is_empty())
			.map(PathBuf::from)
			.or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("state")))
	};
	Some(base?.join("auxtools").join("repl_history"))
}

pub fn config_dir() -> Option<PathBuf> {
	if cfg!(windows) {
		return std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("auxtools"));
	}
	std::env::var_os("XDG_CONFIG_HOME")
		.filter(|dir| !dir.is_empty())
		.map(PathBuf::from)
		.or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
		.map(|dir| dir.join("auxtools"))
}

impl Repl {
	fn start(&mut self, args: &args::Repl, pid: Option<u32>) -> Result<()> {
		if !args.nx {
			if let Some(rc) = config_dir().map(|dir| dir.join("replrc")).filter(|rc| rc.is_file()) {
				self.source_file(&rc, true);
			}
		}
		let attached = match (&args.dmb, pid) {
			(Some(dmb), _) => self.launch(&dmb.to_string_lossy(), true),
			(None, Some(pid)) => self.attach(pid),
			(None, None) => self.attach_only_world()
		};
		if let Err(Failure(code, why)) = attached {
			self.fail_with(code, &why);
			if self.batch {
				return self.finish();
			}
		}
		if !args.nx {
			self.source_trusted_project_file();
		}
		for file in &args.files {
			self.queue_file(file);
		}
		for command in &args.commands {
			self.pending.push_back(command.clone());
		}
		if args.tui {
			if let Err(why) = self.tui_enable(None) {
				self.fail(&why);
			}
		}
		self.main_loop();
		self.finish()
	}

	fn finish(&mut self) -> Result<()> {
		self.tui_disable_quietly();
		self.reader.stop();
		let code = self.quitting.unwrap_or(0).max(if self.batch { self.failed.unwrap_or(0) } else { 0 });
		if let Some(attached) = self.attached.as_mut() {
			attached.world.leave();
		}
		self.attached = None;
		match code {
			0 => Ok(()),
			code => Err(Failure(code, String::new()))
		}
	}

	fn main_loop(&mut self) {
		loop {
			if self.quitting.is_some() {
				return;
			}
			if let Some(line) = self.pending.pop_front() {
				self.catch_up();
				self.run_line(&line, false);
				continue;
			}
			if self.batch {
				self.quit_now();
				continue;
			}
			if self.screen.is_some() {
				self.tui_step();
				continue;
			}
			if self.asked == 0 {
				self.update_prompt();
				self.asked += 1;
				self.reader.ask();
			}
			let input = self.next_input(Some(Duration::from_millis(500)));
			match input {
				Some(Input::Line(line)) => {
					self.paged = Paging::default();
					let line = input::joined(&line);
					self.run_line(&line, true);
				}
				Some(Input::Cancelled) => {}
				Some(Input::Ended) => {
					if !self.reader.interactive || self.screen.is_none() {
						if self.reader.interactive {
							self.say("quit");
						}
						self.run_line("quit", false);
						if self.quitting.is_none() && !self.reader.interactive {
							self.quitting = Some(0);
						}
					}
				}
				Some(other) => self.handle(other),
				None => self.tick()
			}
		}
	}

	pub const fn reading(&self) -> bool {
		self.asked > 0
	}

	const fn received(&mut self, input: Input) -> Input {
		if matches!(input, Input::Line(_) | Input::Cancelled | Input::Ended) {
			self.asked = self.asked.saturating_sub(1);
		}
		input
	}

	pub fn catch_up(&mut self) {
		while let Ok(input) = self.inputs.try_recv() {
			let input = self.received(input);
			match input {
				Input::World { .. } | Input::Closed { .. } | Input::Connected { .. } | Input::Stderr(_) => self.handle(input),
				other => self.deferred.push_back(other)
			}
		}
	}

	fn next_input(&mut self, wait: Option<Duration>) -> Option<Input> {
		self.next_input_where(wait, |_| true)
	}

	pub fn next_event(&mut self, wait: Option<Duration>) -> Option<Input> {
		self.next_input_where(wait, |input| !matches!(input, Input::Line(_) | Input::Cancelled | Input::Ended))
	}

	pub fn next_input_where(&mut self, wait: Option<Duration>, takes: impl Fn(&Input) -> bool) -> Option<Input> {
		if let Some(at) = self.deferred.iter().position(&takes) {
			return self.deferred.remove(at);
		}
		match wait {
			Some(wait) => match self.inputs.recv_timeout(wait) {
				Ok(input) => Some(self.received(input)),
				Err(RecvTimeoutError::Timeout) => None,
				Err(RecvTimeoutError::Disconnected) => {
					self.quitting.get_or_insert(1);
					None
				}
			},
			None => self.inputs.recv().ok().map(|input| self.received(input))
		}
	}

	fn handle(&mut self, input: Input) {
		match input {
			Input::World { generation, number, event } if generation == self.generation => self.world_event(number, event),
			Input::Closed { generation, reason } if generation == self.generation => self.connection_closed(&reason),
			Input::Connected { generation, found } if generation == self.generation => self.reconnected(found),
			Input::Complete { line, pos, reply } => {
				let found = self.complete(&line, pos);
				let _ = reply.send(found);
			}
			Input::Interrupt => input::clear_interrupt(),
			Input::Stderr(line) => self.event(&line),
			Input::Key(key) => self.tui_key(key),
			Input::Line(line) => self.pending.push_back(line),
			Input::Cancelled | Input::Ended | Input::World { .. } | Input::Closed { .. } | Input::Connected { .. } => {}
		}
	}

	fn tick(&mut self) {
		self.flush_burst(false);
		if self.screen.is_some() {
			self.tui_poll();
		}
	}

	pub fn update_prompt(&mut self) {
		let text = self.prompt_text();
		self.reader.prompt.set(&text, "> ");
	}

	fn prompt_text(&self) -> String {
		let state = match &self.attached {
			None => return format!("({}) ", self.settings.prompt.as_deref().unwrap_or(PROMPT_NAME)),
			Some(attached) => attached.state_word()
		};
		let name = self.attached.as_ref().map(|a| a.name.clone()).unwrap_or_default();
		match &self.settings.prompt {
			Some(prompt) => format!("{} ", prompt.replace("%w", &name).replace("%s", state)),
			None => format!("({} {} {}) ", PROMPT_NAME, name, state)
		}
	}

	pub fn paint(&self, tone: Tone, text: &str) -> String {
		if !self.color || !self.settings.style || text.is_empty() {
			return text.to_owned();
		}
		let code = match tone {
			Tone::Place => "32",
			Tone::Value => "36",
			Tone::Error => "31",
			Tone::Note => "33",
			Tone::Dim => "2",
			Tone::Title => "1"
		};
		format!("\x1b[{}m{}\x1b[0m", code, text)
	}

	const fn styled(&self) -> bool {
		self.color && self.settings.style
	}

	pub const fn sources_painted(&mut self) {
		self.sources.painting = self.styled() && self.settings.sources;
	}

	pub fn say(&mut self, text: &str) {
		if self.paged.quiet {
			return;
		}
		if let Some(screen) = self.screen.as_mut() {
			screen.command_output(text);
			return;
		}
		let text = if self.styled() { text.to_owned() } else { strip_ansi(text) };
		if self.reading() {
			if let Err(text) = self.reader.print(text) {
				println_out(&text);
			}
			return;
		}
		if self.paged.active && self.settings.pagination && self.reader.interactive {
			for line in text.split('\n') {
				if self.paged.quiet {
					return;
				}
				println_out(line);
				self.paged.lines += 1;
				let rows = crossterm::terminal::size().map(|(_, rows)| rows as usize).unwrap_or(24);
				if self.paged.lines + 1 >= rows {
					self.paged.lines = 0;
					self.page_break();
				}
			}
			return;
		}
		println_out(&text);
	}

	fn page_break(&mut self) {
		use crossterm::event::{read, Event, KeyCode, KeyEvent};
		print!("--Type <RET> for more, q to quit, c to continue without paging--");
		let _ = std::io::stdout().flush();
		let _ = crossterm::terminal::enable_raw_mode();
		let key = loop {
			match read() {
				Ok(Event::Key(KeyEvent { code, kind, .. })) if kind != crossterm::event::KeyEventKind::Release => break code,
				Ok(_) => {}
				Err(_) => break KeyCode::Enter
			}
		};
		let _ = crossterm::terminal::disable_raw_mode();
		print!("\r\x1b[K");
		let _ = std::io::stdout().flush();
		match key {
			KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Esc => {
				self.paged.quiet = true;
				println_out("Quit");
			}
			KeyCode::Char('c') | KeyCode::Char('C') => self.paged.active = false,
			_ => {}
		}
	}

	pub fn fail(&mut self, text: &str) {
		self.fail_with(1, text);
	}

	pub fn fail_with(&mut self, code: i32, text: &str) {
		if text.is_empty() {
			return;
		}
		self.failed = Some(self.failed.unwrap_or(0).max(code));
		let painted = self.paint(Tone::Error, text);
		if let Some(screen) = self.screen.as_mut() {
			screen.command_output(&painted);
			return;
		}
		if self.reading() {
			if let Err(text) = self.reader.print(painted) {
				eprintln!("{}", strip_ansi(&text));
			}
			return;
		}
		if self.styled() {
			eprintln!("{}", painted);
		} else {
			eprintln!("{}", text);
		}
	}

	pub fn event(&mut self, text: &str) {
		if let Some(screen) = self.screen.as_mut() {
			screen.log(text);
			return;
		}
		let was = std::mem::take(&mut self.paged);
		self.say(text);
		self.paged = was;
	}

	fn log_point(&mut self, text: String, from: String) {
		let now = Instant::now();
		let burst = &mut self.burst;
		if burst.second.is_none_or(|second| now.duration_since(second) >= Duration::from_secs(1)) {
			self.flush_burst(true);
			self.burst.second = Some(now);
			self.burst.shown = 0;
		}
		if self.burst.shown < BURST || self.screen.is_some() {
			self.burst.shown += 1;
			self.event(&text);
		} else {
			self.burst.hidden += 1;
			self.burst.from.insert(from);
		}
	}

	fn flush_burst(&mut self, force: bool) {
		let due = self.burst.second.is_some_and(|second| second.elapsed() >= Duration::from_secs(1));
		if self.burst.hidden == 0 || !(force || due) {
			return;
		}
		let text = format!(
			"… {} more log-point {} from {} suppressed",
			self.burst.hidden,
			if self.burst.hidden == 1 { "hit" } else { "hits" },
			plural(self.burst.from.len(), "place", "places")
		);
		self.burst.hidden = 0;
		self.burst.from.clear();
		self.burst.second = Some(Instant::now());
		self.burst.shown = 0;
		self.event(&self.paint(Tone::Dim, &text));
	}

	pub fn confirm(&mut self, question: &str) -> bool {
		if !self.settings.confirm {
			return true;
		}
		if self.batch || !self.reader.interactive {
			self.say(&format!("{} (y or n) [answered Y; input not from terminal]", question));
			return true;
		}
		loop {
			match self.ask_line(&format!("{} (y or n) ", question)) {
				None => return false,
				Some(answer) => match answer.trim().to_lowercase().as_str() {
					"y" | "yes" => return true,
					"n" | "no" | "" => return false,
					_ => self.say("Please answer y or n.")
				}
			}
		}
	}

	pub fn ask_line(&mut self, prompt: &str) -> Option<String> {
		if self.screen.is_some() {
			return self.tui_ask(prompt);
		}
		if !self.reader.interactive && self.pending.is_empty() && self.batch {
			return None;
		}
		let was = self.reader.prompt.get();
		self.reader.prompt.set(prompt, "> ");
		let mut breaking = self.reading() && self.reader.interactive;
		if breaking {
			self.reader.interrupt();
		} else if !self.reading() {
			self.asked += 1;
			self.reader.ask();
		}
		let answer = loop {
			let Ok(input) = self.inputs.recv() else { break None };
			match self.received(input) {
				Input::Line(line) if breaking => {
					self.deferred.push_back(Input::Line(line));
					breaking = false;
					self.asked += 1;
					self.reader.ask();
				}
				Input::Cancelled if breaking => {
					breaking = false;
					self.asked += 1;
					self.reader.ask();
				}
				Input::Line(line) => break Some(line),
				Input::Cancelled | Input::Ended => break None,
				Input::Complete { reply, .. } => {
					let _ = reply.send(vec![]);
				}
				other => self.deferred.push_back(other)
			}
		};
		self.reader.prompt.set(&was, "> ");
		answer
	}

	pub fn read_block(&mut self, prompt: &str) -> Vec<String> {
		let mut lines = vec![];
		loop {
			let next = match self.pending.pop_front() {
				Some(line) => Some(line),
				None if self.sourcing > 0 || self.batch => None,
				None => self.ask_line(prompt)
			};
			match next {
				None => return lines,
				Some(line) if line.trim() == "end" => return lines,
				Some(line) => lines.push(line)
			}
		}
	}

	fn quit_now(&mut self) {
		if self.quitting.is_some() {
			return;
		}
		if let Err(Failure(code, why)) = self.leave_world(true) {
			self.fail_with(code, &why);
		}
		self.quitting = Some(0);
	}

	pub fn world(&mut self) -> Result<&mut World> {
		match self.attached.as_mut() {
			None => Err("No world attached. Use 'attach PID' or 'launch WORLD.dmb'.".into()),
			Some(attached) if attached.reconnecting.is_some() => {
				Err("The world is rebooting or its connection was lost; wait for it to reconnect, or use 'reconnect'.".into())
			}
			Some(attached) => Ok(&mut attached.world)
		}
	}

	pub fn ask(&mut self, request: Request) -> Result<Response> {
		let world = self.world()?;
		let response = world.request(request);
		if let Err(Failure(super::HUNG_UP, _)) = &response {
			return Err("lost connection to the world. Use 'reconnect' to try again.".into());
		}
		response
	}

	pub fn tell(&mut self, request: &Request) -> Result<()> {
		self.world()?.tell(request)
	}
}

fn println_out(text: &str) {
	let mut out = std::io::stdout().lock();
	if writeln!(out, "{}", text).and_then(|()| out.flush()).is_err() {
		std::process::exit(0);
	}
}

pub fn strip_ansi(text: &str) -> String {
	if !text.contains('\x1b') {
		return text.to_owned();
	}
	let mut out = String::with_capacity(text.len());
	let mut chars = text.chars();
	while let Some(c) = chars.next() {
		if c == '\x1b' {
			for c in chars.by_ref() {
				if c.is_ascii_alphabetic() {
					break;
				}
			}
			continue;
		}
		out.push(c);
	}
	out
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
	format!("{} {}", n, if n == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
	#[test]
	fn colours_come_off() {
		assert_eq!(super::strip_ansi("\x1b[31merror\x1b[0m here"), "error here");
		assert_eq!(super::strip_ansi("plain"), "plain");
	}
}
