mod editor;
pub mod layout;
pub mod screen;

use std::{
	collections::{HashMap, HashSet, VecDeque},
	io::{IsTerminal, Write},
	path::PathBuf,
	sync::{
		atomic::{AtomicBool, Ordering},
		Arc
	},
	thread::JoinHandle,
	time::{Duration, Instant}
};

use auxtools_protocol::*;
use crossterm::{
	event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind},
	execute,
	style::Color,
	terminal
};

use self::{
	editor::Editor,
	layout::{Node, Sizes},
	screen::{Rect, Screen, Style}
};
use super::{
	breaks::Role,
	input::{self, Input},
	values, Repl
};
use crate::cli::{proc_name, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Border {
	Ascii,
	Acs,
	Space
}

impl Border {
	pub fn parse(text: &str) -> std::result::Result<Self, String> {
		match text {
			"ascii" => Ok(Self::Ascii),
			"acs" => Ok(Self::Acs),
			"space" => Ok(Self::Space),
			other => Err(format!("Undefined item: \"{}\" (expected ascii, acs or space).", other))
		}
	}

	pub const fn name(self) -> &'static str {
		match self {
			Self::Ascii => "ascii",
			Self::Acs => "acs",
			Self::Space => "space"
		}
	}
}

const MIN_WIDTH: u16 = 80;
const MIN_HEIGHT: u16 = 24;

#[derive(Default, Clone)]
struct List {
	rows: Vec<String>,
	keys: Vec<String>,
	selected: usize,
	top: usize
}

impl List {
	fn scroll(&mut self, by: i64, height: usize) {
		let max = self.rows.len().saturating_sub(1);
		self.selected = (self.selected as i64 + by).clamp(0, max as i64) as usize;
		if self.selected < self.top {
			self.top = self.selected;
		}
		if height > 0 && self.selected >= self.top + height {
			self.top = self.selected + 1 - height;
		}
	}
}

#[derive(Clone)]
struct VarRow {
	depth: usize,
	label: String,
	text: String,
	expression: Option<String>,
	expandable: bool,
	expanded: bool,
	changed: bool,
	group: bool
}

#[derive(Default)]
struct Source {
	file: Option<String>,
	lines: Vec<String>,
	code: std::collections::BTreeSet<u32>,
	marks: HashMap<u32, (bool, bool, bool, bool)>,
	current: Option<u32>,
	top: usize,
	cursor: u32,
	follow: bool
}

pub struct Tui {
	screen: Screen,
	layout_name: String,
	layout: Node,
	custom: Vec<(String, Node)>,
	rects: Vec<(String, Rect)>,
	focus: String,
	commands: VecDeque<String>,
	command_scroll: usize,
	logs: VecDeque<String>,
	log_scroll: usize,
	log_cap: usize,
	editor: Editor,
	asking: Option<String>,
	source: Source,
	asm: List,
	asm_current: Option<usize>,
	vars: Vec<VarRow>,
	vars_list: List,
	expanded: HashMap<String, HashSet<String>>,
	previous: HashMap<String, String>,
	stack: List,
	threads: List,
	breaks: List,
	status: String,
	running: bool,
	dirty: bool,
	single_key: bool,
	single_key_once: bool,
	ctrl_x: bool,
	heights: HashMap<String, u16>,
	widths: HashMap<String, u16>,
	active: Arc<AtomicBool>,
	reader: Option<JoinHandle<()>>,
	stderr: Option<Stderr>,
	polled: Instant,
	world_time: Option<f64>,
	busy: bool,
	small: bool,
	mouse: bool
}

impl Tui {
	pub fn command_output(&mut self, text: &str) {
		for line in text.split('\n') {
			self.commands.push_back(line.to_owned());
		}
		while self.commands.len() > 5000 {
			self.commands.pop_front();
		}
		self.command_scroll = 0;
		self.dirty = true;
	}

	pub fn log(&mut self, text: &str) {
		let stamp = clock();
		for line in text.trim_start_matches('\n').split('\n') {
			self.logs.push_back(format!("{} {}", stamp, line));
		}
		while self.logs.len() > self.log_cap.max(10) {
			self.logs.pop_front();
		}
		self.log_scroll = 0;
		self.dirty = true;
		if !self.rects.iter().any(|(name, _)| name == "log") {
			let last = self.logs.back().cloned().unwrap_or_default();
			self.commands.push_back(last);
		}
	}

	fn rect(&self, name: &str) -> Option<Rect> {
		self.rects.iter().find(|(n, _)| n == name).map(|(_, r)| *r)
	}

	fn layout_windows(&mut self) {
		let (width, height) = (self.screen.width, self.screen.height);
		self.small = width < MIN_WIDTH || height < MIN_HEIGHT;
		self.rects.clear();
		let sizes = Sizes {
			heights: &self.heights,
			widths: &self.widths
		};
		layout::place(
			&self.layout,
			Rect {
				x: 0,
				y: 0,
				w: width,
				h: height
			},
			&sizes,
			&mut self.rects
		);
		if self.rect(&self.focus).is_none() {
			self.focus = "cmd".to_owned();
		}
	}

	fn windows(&self) -> Vec<String> {
		self.rects.iter().map(|(name, _)| name.clone()).filter(|name| name != "status").collect()
	}

	fn shift_focus(&mut self, by: i64) {
		let windows = self.windows();
		let at = windows.iter().position(|w| *w == self.focus).unwrap_or(0) as i64;
		let next = (at + by).rem_euclid(windows.len().max(1) as i64) as usize;
		if let Some(name) = windows.get(next) {
			self.focus = name.clone();
		}
		self.dirty = true;
	}
}

struct Stderr {
	#[cfg(unix)]
	saved: i32
}

#[cfg(unix)]
fn redirect_stderr(inbox: input::Inbox) -> Option<Stderr> {
	use std::{io::BufRead, os::fd::FromRawFd};
	unsafe {
		let mut fds = [0; 2];
		if libc::pipe(fds.as_mut_ptr()) != 0 {
			return None;
		}
		let saved = libc::dup(2);
		if saved < 0 || libc::dup2(fds[1], 2) < 0 {
			return None;
		}
		libc::close(fds[1]);
		let reading = std::fs::File::from_raw_fd(fds[0]);
		std::thread::spawn(move || {
			for line in std::io::BufReader::new(reading).lines() {
				let Ok(line) = line else { return };
				if inbox.send(Input::Stderr(line)).is_err() {
					return;
				}
			}
		});
		Some(Stderr { saved })
	}
}

#[cfg(not(unix))]
fn redirect_stderr(_: input::Inbox) -> Option<Stderr> {
	None
}

fn restore_stderr(stderr: Option<Stderr>) {
	#[cfg(unix)]
	if let Some(stderr) = stderr {
		unsafe {
			libc::dup2(stderr.saved, 2);
			libc::close(stderr.saved);
		}
	}
	#[cfg(not(unix))]
	let _ = stderr;
}

fn restore_terminal() {
	let mut out = std::io::stdout();
	let _ = execute!(
		out,
		event::DisableMouseCapture,
		terminal::LeaveAlternateScreen,
		crossterm::cursor::Show,
		crossterm::style::SetAttribute(crossterm::style::Attribute::Reset)
	);
	let _ = terminal::disable_raw_mode();
}

fn clock() -> String {
	let seconds = std::time::SystemTime::now()
		.duration_since(std::time::UNIX_EPOCH)
		.map_or(0, |d| d.as_secs());
	format!("{:02}:{:02}:{:02}", seconds / 3600 % 24, seconds / 60 % 60, seconds % 60)
}

fn layout_file() -> Option<PathBuf> {
	let base = if cfg!(windows) {
		std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
	} else {
		std::env::var_os("XDG_STATE_HOME")
			.filter(|dir| !dir.is_empty())
			.map(PathBuf::from)
			.or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("state")))
	};
	Some(base?.join("auxtools").join("tui_layout"))
}

fn history_lines() -> Vec<String> {
	let Some(file) = super::history_file() else {
		return vec![];
	};
	std::fs::read_to_string(file)
		.map(|text| text.lines().filter(|l| !l.trim().is_empty()).map(|l| l.replace("<\\n>", " ")).collect())
		.unwrap_or_default()
}

impl Repl {
	pub fn tui_enable(&mut self, name: Option<&str>) -> std::result::Result<(), String> {
		if self.screen.is_some() {
			if let Some(name) = name {
				return self.tui_switch(name);
			}
			return Ok(());
		}
		if self.batch {
			return Err("The TUI is not available in batch mode.".to_owned());
		}
		if !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal() {
			return Err("Cannot enable the TUI when output is not a terminal.".to_owned());
		}
		let (width, height) = terminal::size().map_err(|e| e.to_string())?;
		if width < MIN_WIDTH || height < MIN_HEIGHT {
			return Err(format!(
				"The terminal is too small for the TUI ({}x{}; it needs at least {}x{}).",
				width, height, MIN_WIDTH, MIN_HEIGHT
			));
		}
		let remembered = layout_file()
			.and_then(|file| std::fs::read_to_string(file).ok())
			.map(|text| text.trim().to_owned());
		let layout_name = name.map(str::to_owned).or(remembered).unwrap_or_else(|| "debug".to_owned());
		let layout = layout::builtin(&layout_name).unwrap_or_else(|| layout::builtin("debug").unwrap());
		let layout_name = if layout::builtin(&layout_name).is_some() {
			layout_name
		} else {
			"debug".to_owned()
		};
		terminal::enable_raw_mode().map_err(|e| e.to_string())?;
		let mut out = std::io::stdout();
		let _ = execute!(out, terminal::EnterAlternateScreen);
		if self.settings.mouse {
			let _ = execute!(out, event::EnableMouseCapture);
		}
		let hook = std::panic::take_hook();
		std::panic::set_hook(Box::new(move |info| {
			restore_terminal();
			hook(info);
		}));
		let active = Arc::new(AtomicBool::new(true));
		let reader = {
			let active = active.clone();
			let inbox = self.inbox.clone();
			std::thread::Builder::new()
				.name("tui keys".to_owned())
				.spawn(move || {
					while active.load(Ordering::SeqCst) {
						if !event::poll(Duration::from_millis(50)).unwrap_or(false) {
							continue;
						}
						let Ok(read) = event::read() else { continue };
						if let Event::Key(KeyEvent {
							code: KeyCode::Char('c'),
							modifiers,
							kind: KeyEventKind::Press,
							..
						}) = &read
						{
							if modifiers.contains(KeyModifiers::CONTROL) {
								input::interrupt();
							}
						}
						if inbox.send(Input::Key(read)).is_err() {
							return;
						}
					}
				})
				.ok()
		};
		let stderr = redirect_stderr(self.inbox.clone());
		let mut editor = Editor::default();
		editor.history = history_lines();
		let mut tui = Tui {
			screen: Screen::new(width, height),
			layout_name,
			layout,
			custom: vec![],
			rects: vec![],
			focus: "cmd".to_owned(),
			commands: VecDeque::new(),
			command_scroll: 0,
			logs: VecDeque::new(),
			log_scroll: 0,
			log_cap: self.settings.log_lines,
			editor,
			asking: None,
			source: Source::default(),
			asm: List::default(),
			asm_current: None,
			vars: vec![],
			vars_list: List::default(),
			expanded: HashMap::new(),
			previous: HashMap::new(),
			stack: List::default(),
			threads: List::default(),
			breaks: List::default(),
			status: String::new(),
			running: true,
			dirty: true,
			single_key: false,
			single_key_once: false,
			ctrl_x: false,
			heights: HashMap::new(),
			widths: HashMap::new(),
			active,
			reader,
			stderr,
			polled: Instant::now() - Duration::from_secs(5),
			world_time: None,
			busy: false,
			small: false,
			mouse: self.settings.mouse
		};
		if let Some(old) = self.tui_custom.take() {
			tui.custom = old;
			if let Some((_, node)) = tui.custom.iter().find(|(n, _)| *n == tui.layout_name) {
				tui.layout = node.clone();
			}
		}
		tui.layout_windows();
		self.screen = Some(Box::new(tui));
		self.tui_refresh();
		Ok(())
	}

	fn tui_switch(&mut self, name: &str) -> std::result::Result<(), String> {
		let Some(tui) = self.screen.as_mut() else {
			return Ok(());
		};
		let names: Vec<String> = layout::BUILTIN
			.iter()
			.map(|n| (*n).to_owned())
			.chain(tui.custom.iter().map(|(n, _)| n.clone()))
			.collect();
		let name = match name {
			"next" | "prev" => {
				let at = names.iter().position(|n| *n == tui.layout_name).unwrap_or(0) as i64;
				let by = if name == "next" { 1 } else { -1 };
				names[(at + by).rem_euclid(names.len() as i64) as usize].clone()
			}
			name => name.to_owned()
		};
		let node = layout::builtin(&name)
			.or_else(|| tui.custom.iter().find(|(n, _)| *n == name).map(|(_, node)| node.clone()))
			.ok_or_else(|| format!("Unknown layout \"{}\". Layouts: {}.", name, names.join(", ")))?;
		tui.layout = node;
		tui.layout_name = name.clone();
		tui.layout_windows();
		tui.screen.force();
		if let Some(file) = layout_file() {
			if let Some(dir) = file.parent() {
				let _ = std::fs::create_dir_all(dir);
			}
			let _ = std::fs::write(file, &name);
		}
		self.tui_refresh();
		Ok(())
	}

	pub fn tui_disable_quietly(&mut self) {
		let Some(mut tui) = self.screen.take() else {
			return;
		};
		tui.active.store(false, Ordering::SeqCst);
		if let Some(reader) = tui.reader.take() {
			let _ = reader.join();
		}
		restore_stderr(tui.stderr.take());
		restore_terminal();
		let _ = std::panic::take_hook();
		self.tui_custom = Some(std::mem::take(&mut tui.custom));
		while let Ok(input) = self.inputs.try_recv() {
			if !matches!(input, Input::Key(_)) {
				self.deferred.push_back(input);
			}
		}
	}

	pub fn tui_step(&mut self) {
		self.tui_render();
		match self.next_input(Some(Duration::from_millis(250))) {
			Some(Input::Key(key)) => self.tui_key(key),
			Some(Input::Interrupt) => input::clear_interrupt(),
			Some(Input::Line(line)) => self.run_line(&line, true),
			Some(other) => self.handle(other),
			None => self.tick()
		}
	}

	pub fn tui_poll(&mut self) {
		let running = self.attached.as_ref().is_some_and(|a| a.paused.is_none() && a.reconnecting.is_none());
		let due = self.screen.as_ref().is_some_and(|tui| tui.polled.elapsed() >= Duration::from_secs(1));
		if running && due {
			let time = match self.ask(Request::Uptime) {
				Ok(Response::Uptime { world_time_ds, .. }) => Some(world_time_ds),
				_ => None
			};
			let status = self.tui_status();
			if let Some(tui) = self.screen.as_mut() {
				tui.polled = Instant::now();
				tui.world_time = time;
				tui.status = status;
				tui.dirty = true;
			}
		}
		self.tui_render();
	}

	pub fn tui_redraw(&mut self) {
		if let Some(tui) = self.screen.as_mut() {
			tui.screen.force();
			tui.dirty = true;
		}
		self.tui_render();
	}

	fn tui_status(&self) -> String {
		let Some(attached) = self.attached.as_ref() else {
			return " not attached │ use 'attach PID' or 'launch WORLD.dmb'".to_owned();
		};
		let time = self.screen.as_ref().and_then(|t| t.world_time);
		let mut parts = vec![format!(" {} pid {}", attached.name, attached.pid)];
		match (&attached.paused, &attached.reconnecting) {
			(_, Some(_)) => parts.push("REBOOTING".to_owned()),
			(None, _) => parts.push("RUNNING".to_owned()),
			(Some(stop), _) => {
				let why = match &stop.reason {
					BreakpointReason::Breakpoint => {
						let hit = self.breaks.by_claims(&stop.paused_by);
						match hit.first() {
							Some(&i) => format!("breakpoint {}", self.breaks.list[i].number),
							None => "breakpoint (not ours)".to_owned()
						}
					}
					BreakpointReason::Step => "step".to_owned(),
					BreakpointReason::Pause => "pause".to_owned(),
					BreakpointReason::Runtime { .. } => "runtime error".to_owned(),
					BreakpointReason::Data { .. } => "watchpoint".to_owned()
				};
				parts.push(format!("PAUSED {}", why));
				parts.push(format!(
					"thread {} frame {}",
					if attached.thread == 0 {
						"1".to_owned()
					} else {
						format!("#{}", attached.thread)
					},
					attached.frame
				));
				let row = self.screen.as_ref().and_then(|t| t.stack.rows.get(attached.frame as usize).cloned());
				match row {
					Some(row) => parts.push(row.split_whitespace().skip(1).collect::<Vec<_>>().join(" ")),
					None => {
						if let Some(proc) = &attached.last_stop_proc {
							parts.push(proc.path.rsplit('/').next().unwrap_or(&proc.path).to_owned());
						}
					}
				}
			}
		}
		if let Some(time) = time {
			parts.push(format!("world.time {}", crate::cli::log::number(time)));
		}
		if attached.paused.is_some() && attached.ours && self.settings.hold_max > 0.0 {
			parts.push(format!("hold {}s", self.settings.hold_max));
		}
		parts.join(" │ ")
	}

	pub fn tui_refresh(&mut self) {
		if self.screen.is_none() {
			return;
		}
		let paused = self.attached.as_ref().is_some_and(|a| a.paused.is_some() && a.reconnecting.is_none());
		let status = self.tui_status();
		let breaks = self.tui_breaks();
		if let Some(tui) = self.screen.as_mut() {
			tui.status = status;
			tui.breaks.rows = breaks.0;
			tui.breaks.keys = breaks.1;
			tui.running = !paused;
			tui.dirty = true;
		}
		if !paused {
			let file = self.screen.as_ref().and_then(|t| t.source.file.clone());
			if let Some(file) = file {
				let marks = self.breakpoint_lines(&file);
				if let Some(tui) = self.screen.as_mut() {
					tui.source.marks = marks;
				}
			}
			self.tui_render();
			return;
		}
		let Ok(frame) = self.selected_frame() else {
			self.tui_render();
			return;
		};
		if let (Some(file), Some(line)) = (frame.file.clone(), frame.line) {
			self.tui_load_source(&file, Some(line), true);
		}
		let asm = self.tui_asm(&frame);
		let stack = self.tui_stack();
		let threads = self.tui_threads();
		let vars = self.tui_vars(&frame);
		if let Some(tui) = self.screen.as_mut() {
			tui.stack.rows = stack.clone();
		}
		let status = self.tui_status();
		if let Some(tui) = self.screen.as_mut() {
			tui.asm.rows = asm.0;
			tui.asm_current = asm.1;
			if let Some(current) = asm.1 {
				let height = tui.rect("asm").map_or(10, |r| r.h.saturating_sub(2) as usize);
				if current < tui.asm.top || current >= tui.asm.top + height {
					tui.asm.top = current.saturating_sub(height / 2);
				}
			}
			tui.stack.rows = stack;
			tui.stack.selected = self.attached.as_ref().map_or(0, |a| a.frame as usize);
			tui.threads.rows = threads;
			tui.vars = vars;
			tui.vars_list.rows = tui.vars.iter().map(|v| v.label.clone()).collect();
			tui.vars_list.selected = tui.vars_list.selected.min(tui.vars.len().saturating_sub(1));
			tui.status = status;
			tui.dirty = true;
		}
		self.tui_render();
	}

	fn tui_breaks(&self) -> (Vec<String>, Vec<String>) {
		let mut rows = vec![];
		let mut keys = vec![];
		for b in self.breaks.list.iter().filter(|b| b.role != Role::Internal) {
			rows.push(format!(
				"{:>3} {} {:<10} {}",
				b.number,
				if b.enabled { "y" } else { "n" },
				b.kind(),
				b.place()
			));
			keys.push(b.number.to_string());
		}
		(rows, keys)
	}

	fn tui_load_source(&mut self, file: &str, current: Option<u32>, follow: bool) {
		self.sources_painted();
		let root = self.root();
		let lines = self
			.sources
			.text(root.as_deref(), file)
			.cloned()
			.unwrap_or_else(|| vec![format!("(cannot read {})", file)]);
		let code = if self.attached.is_some() {
			self.code_lines(file)
		} else {
			Default::default()
		};
		let marks = self.breakpoint_lines(file);
		let Some(tui) = self.screen.as_mut() else { return };
		let changed = tui.source.file.as_deref() != Some(file);
		let height = tui.rect("src").map_or(20, |r| r.h.saturating_sub(2) as usize);
		tui.source.file = Some(file.to_owned());
		tui.source.lines = lines;
		tui.source.code = code;
		tui.source.marks = marks;
		if let Some(line) = current {
			let moved = tui.source.current != Some(line);
			tui.source.current = Some(line);
			if follow && (changed || moved) {
				tui.source.cursor = line;
				tui.source.top = (line as usize).saturating_sub(height / 2 + 1);
			}
		}
		tui.source.follow = follow;
		tui.dirty = true;
	}

	pub fn tui_show_source(&mut self, file: &str, line: u32) {
		self.tui_load_source(file, None, false);
		if let Some(tui) = self.screen.as_mut() {
			let height = tui.rect("src").map_or(20, |r| r.h.saturating_sub(2) as usize);
			tui.source.cursor = line;
			tui.source.top = (line as usize).saturating_sub(height / 2 + 1);
		}
		self.tui_render();
	}

	fn tui_asm(&mut self, frame: &StackFrame) -> (Vec<String>, Option<usize>) {
		let Ok(Response::Disassemble(Ok(disassembly))) = self.ask(Request::Disassemble { code: frame.code }) else {
			return (vec!["(not disassembled)".to_owned()], None);
		};
		let marks: HashSet<u32> = self
			.breaks
			.list
			.iter()
			.flat_map(|b| b.claims.iter())
			.filter(|c| c.at.proc == frame.instruction.proc)
			.map(|c| c.at.offset_words)
			.collect();
		let mut rows = vec![];
		let mut current = None;
		let mut line = None;
		for instruction in &disassembly.instructions {
			if instruction.line.is_some() && instruction.line != line {
				line = instruction.line;
				rows.push(format!("\x1b[2m  line {}\x1b[0m", line.unwrap()));
			}
			let here = u32::from(instruction.offset_words) == frame.instruction.offset_words;
			if here {
				current = Some(rows.len());
			}
			let mark = if marks.contains(&u32::from(instruction.offset_words)) {
				'B'
			} else {
				' '
			};
			rows.push(format!(
				"{}{} 0x{:04x}  {}",
				mark,
				if here { "=>" } else { "  " },
				instruction.offset_words,
				if instruction.text.is_empty() {
					"(not disassembled)"
				} else {
					&instruction.text
				}
			));
		}
		(rows, current)
	}

	fn tui_stack(&mut self) -> Vec<String> {
		let stack = self.selected_stack();
		let frames = self.frames(stack, 0, Some(100)).unwrap_or_default();
		frames
			.iter()
			.enumerate()
			.map(|(i, frame)| {
				let name = proc_name(&frame.instruction.proc);
				let short: String = name
					.split('/')
					.filter(|p| !p.is_empty())
					.rev()
					.take(2)
					.collect::<Vec<_>>()
					.into_iter()
					.rev()
					.collect::<Vec<_>>()
					.join("/");
				let line = frame
					.line
					.map(|l| format!(":{}", l))
					.unwrap_or_else(|| format!("+0x{:x}", frame.instruction.offset_words));
				format!("#{:<2} {} {}", i, short, line)
			})
			.collect()
	}

	fn tui_threads(&mut self) -> Vec<String> {
		self.threads()
			.unwrap_or_default()
			.iter()
			.enumerate()
			.map(|(i, t)| format!("{:>2} {} {}", i + 1, if t.sleeping { "zz" } else { "->" }, t.name))
			.collect()
	}

	fn tui_vars(&mut self, frame: &StackFrame) -> Vec<VarRow> {
		let proc = frame.instruction.proc.path.clone();
		let expanded = self.screen.as_ref().and_then(|t| t.expanded.get(&proc).cloned()).unwrap_or_default();
		let previous = self.screen.as_ref().map(|t| t.previous.clone()).unwrap_or_default();
		let Ok(Response::Scopes { arguments, locals, .. }) = self.ask(Request::Scopes { frame_id: frame.id }) else {
			return vec![];
		};
		let args = self.rendered_vars(arguments).unwrap_or_default();
		let locals = self.rendered_vars(locals).unwrap_or_default();
		let mut rows = vec![];
		let mut seen = HashMap::new();
		let group = |label: &str| VarRow {
			depth: 0,
			label: label.to_owned(),
			text: String::new(),
			expression: None,
			expandable: false,
			expanded: true,
			changed: false,
			group: true
		};
		rows.push(group("args"));
		for (name, value) in args.iter().filter(|(n, _)| n != "src" && n != "usr") {
			self.tui_var_row(&mut rows, 1, name, name, value, &expanded, &previous, &mut seen);
		}
		for (name, value) in args.iter().filter(|(n, _)| n == "src" || n == "usr") {
			self.tui_var_row(&mut rows, 0, name, name, value, &expanded, &previous, &mut seen);
		}
		rows.push(group("locals"));
		for (name, value) in &locals {
			self.tui_var_row(&mut rows, 1, name, name, value, &expanded, &previous, &mut seen);
		}
		let displays: Vec<(String, String)> = self
			.displays
			.list
			.iter()
			.filter(|d| d.enabled)
			.map(|d| (d.expression.clone(), d.format.clone()))
			.collect();
		if !displays.is_empty() {
			rows.push(group("display"));
			for (expression, format) in displays {
				let text = self.evaluate_shown(&expression, &format).unwrap_or_else(|e| format!("<error: {}>", e.1));
				let changed = previous.get(&expression).is_some_and(|before| *before != text);
				seen.insert(expression.clone(), text.clone());
				rows.push(VarRow {
					depth: 1,
					label: expression.clone(),
					text,
					expression: None,
					expandable: false,
					expanded: false,
					changed,
					group: false
				});
			}
		}
		if let Some(tui) = self.screen.as_mut() {
			tui.previous = seen;
		}
		rows
	}

	#[allow(clippy::too_many_arguments)]
	fn tui_var_row(
		&mut self,
		rows: &mut Vec<VarRow>,
		depth: usize,
		label: &str,
		expression: &str,
		value: &Rendered,
		expanded: &HashSet<String>,
		previous: &HashMap<String, String>,
		seen: &mut HashMap<String, String>
	) {
		let text = values::compact(value);
		let expandable = matches!(value, Rendered::Object { .. } | Rendered::List { len: 1.., .. });
		let open = expandable && expanded.contains(expression) && depth < 6;
		let changed = previous.get(expression).is_some_and(|before| *before != text);
		seen.insert(expression.to_owned(), text.clone());
		rows.push(VarRow {
			depth,
			label: label.to_owned(),
			text: if let Rendered::Object { name: Some(name), .. } = value {
				format!("{} {}", text, values::quoted(name, 30))
			} else {
				text
			},
			expression: Some(expression.to_owned()),
			expandable,
			expanded: open,
			changed,
			group: false
		});
		if !open || rows.len() > 2000 {
			return;
		}
		let children = match self.evaluate(expression, 2) {
			Ok((Rendered::Object { vars: Some(vars), .. }, _)) => vars
				.into_iter()
				.map(|(name, value)| (name.clone(), format!("({}).{}", expression, name), value))
				.collect::<Vec<_>>(),
			Ok((Rendered::List { entries: Some(entries), .. }, _)) => entries
				.into_iter()
				.take(200)
				.enumerate()
				.map(|(i, (key, value))| match value {
					Some(value) => (format!("[{}]", values::compact(&key)), format!("({})[{}]", expression, i + 1), value),
					None => (format!("[{}]", i + 1), format!("({})[{}]", expression, i + 1), key)
				})
				.collect(),
			_ => vec![]
		};
		for (label, child, value) in children {
			self.tui_var_row(rows, depth + 1, &label, &child, &value, expanded, previous, seen);
		}
	}

	pub fn tui_render(&mut self) {
		let styled = self.styled();
		let border = self.settings.border;
		let compact = self.settings.compact_source;
		let prompt = self.prompt_text();
		let Some(tui) = self.screen.as_mut() else { return };
		if !tui.dirty {
			return;
		}
		tui.dirty = false;
		tui.screen.clear();
		if tui.small {
			let text = format!(
				"Terminal too small for the TUI: {}x{} (needs {}x{}).",
				tui.screen.width, tui.screen.height, MIN_WIDTH, MIN_HEIGHT
			);
			let width = tui.screen.width;
			tui.screen.text(0, 0, width, &text, Style::PLAIN);
			let _ = tui.screen.flush(&mut std::io::stdout());
			return;
		}
		let rects = tui.rects.clone();
		for (name, rect) in &rects {
			let focused = tui.focus == *name && name != "cmd";
			draw(tui, name, *rect, border, focused, compact, &prompt, styled);
		}
		let _ = tui.screen.flush(&mut std::io::stdout());
	}

	pub fn tui_key(&mut self, event: Event) {
		let Some(tui) = self.screen.as_mut() else {
			return;
		};
		tui.dirty = true;
		match event {
			Event::Resize(width, height) => {
				tui.screen.resize(width, height);
				tui.layout_windows();
				self.tui_render();
			}
			Event::Mouse(mouse) if tui.mouse => self.tui_mouse(mouse),
			Event::Key(key) if key.kind != KeyEventKind::Release => self.tui_press(key),
			_ => {}
		}
		self.tui_render();
	}

	fn tui_mouse(&mut self, mouse: crossterm::event::MouseEvent) {
		let Some(tui) = self.screen.as_mut() else { return };
		let Some((name, rect)) = tui.rects.iter().find(|(_, r)| r.contains(mouse.column, mouse.row)).cloned() else {
			return;
		};
		match mouse.kind {
			MouseEventKind::ScrollUp => scroll(tui, &name, -3),
			MouseEventKind::ScrollDown => scroll(tui, &name, 3),
			MouseEventKind::Down(MouseButton::Left) => {
				let row = mouse.row.saturating_sub(rect.y + 1) as usize;
				match name.as_str() {
					"src" if mouse.column <= rect.x + 3 => {
						let line = (tui.source.top + row + 1) as u32;
						if let Some(file) = tui.source.file.clone() {
							self.toggle_breakpoint(&file, line);
						}
					}
					"src" => {
						tui.source.cursor = (tui.source.top + row + 1) as u32;
						tui.focus = name;
					}
					"stack" => {
						let n = tui.stack.top + row;
						if n < tui.stack.rows.len() {
							self.run_line(&format!("frame {}", n), false);
						}
					}
					"threads" => {
						let n = tui.threads.top + row;
						if n < tui.threads.rows.len() {
							self.run_line(&format!("thread {}", n + 1), false);
						}
					}
					_ => tui.focus = name
				}
			}
			_ => {}
		}
	}

	fn toggle_breakpoint(&mut self, file: &str, line: u32) {
		let existing = self.breaks.list.iter().find(|b| {
			b.role != Role::Internal
				&& (b.claims.iter().any(|c| c.file.as_deref() == Some(file) && c.line == Some(line))
					|| matches!(&b.what, super::breaks::What::Line { file: f, line: l } if f == file && *l == line))
		});
		match existing {
			Some(b) => {
				let number = b.number;
				self.run_line(&format!("delete {}", number), false);
			}
			None => self.run_line(&format!("break {}:{}", file, line), false)
		}
		self.tui_refresh();
	}

	fn tui_press(&mut self, key: KeyEvent) {
		let control = key.modifiers.contains(KeyModifiers::CONTROL);
		let Some(tui) = self.screen.as_mut() else { return };
		if tui.ctrl_x {
			tui.ctrl_x = false;
			match key.code {
				KeyCode::Char('a') | KeyCode::Char('A') => {
					self.tui_disable_quietly();
					self.say("TUI disabled; the world and this session carry on.");
				}
				KeyCode::Char('1') => {
					let _ = self.tui_enable(Some("src"));
				}
				KeyCode::Char('2') => {
					let _ = self.tui_enable(Some("split"));
				}
				KeyCode::Char('o') | KeyCode::Char('O') => tui.shift_focus(1),
				KeyCode::Char('s') | KeyCode::Char('S') => {
					tui.single_key = !tui.single_key;
				}
				_ => {}
			}
			return;
		}
		if control {
			match key.code {
				KeyCode::Char('x') => {
					tui.ctrl_x = true;
					return;
				}
				KeyCode::Char('l') => {
					tui.screen.force();
					return;
				}
				KeyCode::Char('c') => {
					if tui.asking.is_some() {
						tui.asking = None;
						tui.editor.clear();
						tui.editor.set("\u{3}");
						return;
					}
					tui.editor.clear();
					return;
				}
				KeyCode::Char('d') if tui.editor.text.is_empty() && !tui.busy && tui.asking.is_none() => {
					self.tui_submit("quit".to_owned(), false);
					return;
				}
				KeyCode::Char('p') => {
					tui.editor.older();
					return;
				}
				KeyCode::Char('n') => {
					tui.editor.newer();
					return;
				}
				KeyCode::Char('r') => {
					tui.editor.start_search();
					return;
				}
				KeyCode::Char('a') => {
					tui.editor.home();
					return;
				}
				KeyCode::Char('e') => {
					tui.editor.end();
					return;
				}
				KeyCode::Char('k') => {
					tui.editor.kill_end();
					return;
				}
				KeyCode::Char('u') => {
					tui.editor.kill_start();
					return;
				}
				KeyCode::Char('w') => {
					tui.editor.kill_word();
					return;
				}
				KeyCode::Char('b') => {
					tui.editor.left();
					return;
				}
				KeyCode::Char('f') => {
					tui.editor.right();
					return;
				}
				_ => {}
			}
		}
		if tui.single_key && tui.asking.is_none() && !control {
			if let KeyCode::Char(c) = key.code {
				let command = match c {
					'c' => Some("continue".to_owned()),
					'n' => Some("next".to_owned()),
					's' => Some("step".to_owned()),
					'f' => Some("finish".to_owned()),
					'i' => Some("stepi".to_owned()),
					'o' => Some("nexti".to_owned()),
					'u' => Some("up".to_owned()),
					'd' => Some("down".to_owned()),
					'w' => Some("backtrace".to_owned()),
					'v' => Some("info locals".to_owned()),
					'p' => Some("interrupt".to_owned()),
					'b' => tui.source.file.clone().map(|file| format!("break {}:{}", file, tui.source.cursor)),
					'q' => {
						tui.single_key = false;
						None
					}
					other => {
						tui.single_key = false;
						tui.editor.insert(other);
						tui.single_key_once = true;
						None
					}
				};
				if let Some(command) = command {
					if !tui.busy {
						self.tui_submit(command, false);
					}
				}
				return;
			}
		}
		let focus = tui.focus.clone();
		let height = tui.rect(&focus).map_or(10, |r| r.h.saturating_sub(2)) as i64;
		match key.code {
			KeyCode::Up if focus != "cmd" => window_move(tui, &focus, -1, height),
			KeyCode::Down if focus != "cmd" => window_move(tui, &focus, 1, height),
			KeyCode::PageUp => scroll(tui, if focus == "cmd" { "cmd" } else { &focus }, -height),
			KeyCode::PageDown => scroll(tui, if focus == "cmd" { "cmd" } else { &focus }, height),
			KeyCode::Up => tui.editor.older(),
			KeyCode::Down => tui.editor.newer(),
			KeyCode::Home if focus != "cmd" => scroll(tui, &focus, -100_000),
			KeyCode::End if focus != "cmd" => scroll(tui, &focus, 100_000),
			KeyCode::Home => tui.editor.home(),
			KeyCode::End => tui.editor.end(),
			KeyCode::Left if focus == "vars" => self.tui_expand(false),
			KeyCode::Right if focus == "vars" => self.tui_expand(true),
			KeyCode::Left => tui.editor.left(),
			KeyCode::Right => tui.editor.right(),
			KeyCode::Backspace => tui.editor.backspace(),
			KeyCode::Delete => tui.editor.delete(),
			KeyCode::Tab => self.tui_complete(),
			KeyCode::Esc => tui.editor.end_search(),
			KeyCode::Enter if focus != "cmd" && tui.editor.text.is_empty() && tui.asking.is_none() => self.tui_activate(&focus),
			KeyCode::Char(' ') if focus == "breaks" && tui.editor.text.is_empty() => self.tui_break_action(" "),
			KeyCode::Char('d') if focus == "breaks" && tui.editor.text.is_empty() => self.tui_break_action("d"),
			KeyCode::Enter => {
				tui.editor.end_search();
				if tui.asking.is_some() {
					return;
				}
				if tui.busy {
					return;
				}
				let line = tui.editor.submit();
				if tui.single_key_once {
					tui.single_key_once = false;
					tui.single_key = true;
				}
				let recorded = tui.editor.added;
				self.tui_submit(line, recorded);
			}
			KeyCode::Char(c) => tui.editor.insert(c),
			_ => {}
		}
	}

	fn tui_submit(&mut self, line: String, recorded: bool) {
		let prompt = self.prompt_text();
		if let Some(tui) = self.screen.as_mut() {
			tui.command_output(&format!("{}{}", prompt, line));
			tui.busy = true;
		}
		if let Some(file) = super::history_file().filter(|_| recorded) {
			{
				if let Ok(mut out) = std::fs::OpenOptions::new().append(true).create(true).open(file) {
					let _ = writeln!(out, "{}", line);
				}
			}
		}
		self.paged = Default::default();
		self.run_line(&line, true);
		if let Some(tui) = self.screen.as_mut() {
			tui.busy = false;
		}
		self.tui_refresh();
	}

	fn tui_activate(&mut self, focus: &str) {
		let Some(tui) = self.screen.as_mut() else { return };
		match focus {
			"stack" => {
				let n = tui.stack.selected;
				self.run_line(&format!("frame {}", n), false);
			}
			"threads" => {
				let n = tui.threads.selected + 1;
				self.run_line(&format!("thread {}", n), false);
			}
			"vars" => self.tui_expand(true),
			"breaks" => {
				let Some(number) = tui.breaks.keys.get(tui.breaks.selected).cloned() else {
					return;
				};
				let place = self.breaks.index(number.parse().unwrap_or(0)).and_then(|i| {
					let b = &self.breaks.list[i];
					b.claims.first().and_then(|c| Some((c.file.clone()?, c.line?)))
				});
				if let Some((file, line)) = place {
					self.tui_show_source(&file, line);
				}
			}
			"src" => {
				if let Some(file) = tui.source.file.clone() {
					let line = tui.source.cursor;
					self.toggle_breakpoint(&file, line);
				}
			}
			_ => {}
		}
	}

	fn tui_break_action(&mut self, action: &str) {
		let Some(tui) = self.screen.as_mut() else { return };
		let Some(number) = tui.breaks.keys.get(tui.breaks.selected).cloned() else {
			return;
		};
		let enabled = self
			.breaks
			.index(number.parse().unwrap_or(0))
			.is_some_and(|i| self.breaks.list[i].enabled);
		let command = match action {
			"d" => format!("delete {}", number),
			_ if enabled => format!("disable {}", number),
			_ => format!("enable {}", number)
		};
		self.run_line(&command, false);
		self.tui_refresh();
	}

	fn tui_expand(&mut self, open: bool) {
		let Some(tui) = self.screen.as_mut() else { return };
		let Some(row) = tui.vars.get(tui.vars_list.selected).cloned() else {
			return;
		};
		let Some(expression) = row.expression else { return };
		let proc = self
			.attached
			.as_ref()
			.and_then(|a| a.last_stop_proc.as_ref())
			.map(|p| p.path.clone())
			.unwrap_or_default();
		let set = tui.expanded.entry(proc).or_default();
		if open && row.expandable {
			set.insert(expression);
		} else {
			set.remove(&expression);
		}
		self.tui_refresh();
	}

	fn tui_complete(&mut self) {
		let Some(tui) = self.screen.as_ref() else { return };
		let line = tui.editor.line();
		let cursor = tui.editor.text[..tui.editor.cursor].iter().collect::<String>().len();
		let found = self.complete(&line, cursor);
		let Some(tui) = self.screen.as_mut() else { return };
		match found.as_slice() {
			[] => {}
			[one] => {
				let before: String = line[..one.start.min(line.len())].to_owned();
				let after: String = line[cursor.min(line.len())..].to_owned();
				let text = format!("{}{}{}", before, one.text, if one.space { " " } else { "" });
				tui.editor.set(&format!("{}{}", text, after));
				tui.editor.cursor = text.chars().count();
			}
			several => {
				let common = several.iter().map(|c| c.text.as_str()).reduce(|a, b| {
					let n = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
					&a[..a.char_indices().nth(n).map_or(a.len(), |(i, _)| i)]
				});
				let start = several[0].start.min(line.len());
				if let Some(common) = common.filter(|c| c.len() > cursor.saturating_sub(start)) {
					let text = format!("{}{}", &line[..start], common);
					let after = line[cursor.min(line.len())..].to_owned();
					tui.editor.set(&format!("{}{}", text, after));
					tui.editor.cursor = text.chars().count();
				} else {
					let names: Vec<&str> = several.iter().map(|c| c.text.as_str()).take(60).collect();
					tui.command_output(&names.join("  "));
				}
			}
		}
	}

	pub fn tui_ask(&mut self, prompt: &str) -> Option<String> {
		if let Some(tui) = self.screen.as_mut() {
			tui.asking = Some(prompt.to_owned());
			tui.editor.clear();
			tui.dirty = true;
		}
		loop {
			self.tui_render();
			let input = self.next_input_where(Some(Duration::from_millis(250)), |input| {
				matches!(input, Input::Key(_) | Input::Interrupt)
			});
			match input {
				Some(Input::Key(Event::Key(KeyEvent {
					code: KeyCode::Enter,
					kind: KeyEventKind::Press,
					..
				}))) => {
					let tui = self.screen.as_mut()?;
					let line = tui.editor.line();
					tui.editor.clear();
					tui.asking = None;
					tui.command_output(&format!("{}{}", prompt, line));
					return Some(line);
				}
				Some(Input::Key(key)) => {
					self.tui_key(key);
					let tui = self.screen.as_mut()?;
					if tui.asking.is_none() {
						tui.editor.clear();
						return None;
					}
				}
				Some(Input::Interrupt) => input::clear_interrupt(),
				Some(other) => self.deferred.push_back(other),
				None => {}
			}
		}
	}

	pub fn tui_save_layouts(&mut self, file: &str) -> Result<()> {
		if file.is_empty() {
			return Err("Usage: save tui-layouts FILE".into());
		}
		let custom = match self.screen.as_ref() {
			Some(tui) => tui.custom.clone(),
			None => self.tui_custom.clone().unwrap_or_default()
		};
		let text: String = custom
			.iter()
			.map(|(name, node)| format!("tui new-layout {} {}\n", name, node.top_text()))
			.collect();
		std::fs::write(file, text).map_err(|e| format!("Cannot write {}: {}", file, e))?;
		self.say(&format!("Saved {} to '{}'.", super::plural(custom.len(), "layout", "layouts"), file));
		Ok(())
	}

	pub fn tui_layout_names(&self) -> Vec<String> {
		let custom: Vec<String> = match self.screen.as_ref() {
			Some(tui) => tui.custom.iter().map(|(n, _)| n.clone()).collect(),
			None => self
				.tui_custom
				.as_ref()
				.map(|c| c.iter().map(|(n, _)| n.clone()).collect())
				.unwrap_or_default()
		};
		layout::BUILTIN
			.iter()
			.map(|n| (*n).to_owned())
			.chain(custom)
			.chain(["next".to_owned(), "prev".to_owned()])
			.collect()
	}

	pub fn cmd_tui(&mut self, args: &str) -> Result<()> {
		let args = args.trim();
		let (what, rest) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
		match what {
			"enable" => self.tui_enable(None).map_err(Into::into),
			"disable" => {
				self.tui_disable_quietly();
				Ok(())
			}
			"new-layout" => {
				let (name, spec) = rest
					.trim()
					.split_once(char::is_whitespace)
					.ok_or("Usage: tui new-layout NAME WINDOW WEIGHT [WINDOW WEIGHT...]")?;
				if layout::builtin(name).is_some() || name == "next" || name == "prev" {
					return Err(format!("Cannot redefine the built-in layout \"{}\".", name).into());
				}
				let node = layout::parse(spec)?;
				let custom = match self.screen.as_mut() {
					Some(tui) => &mut tui.custom,
					None => self.tui_custom.get_or_insert_with(Vec::new)
				};
				custom.retain(|(n, _)| n != name);
				custom.push((name.to_owned(), node));
				Ok(())
			}
			"window" => {
				let words: Vec<&str> = rest.split_whitespace().collect();
				match words.as_slice() {
					["width", name, n] | ["height", name, n] => {
						let n: u16 = n.parse().map_err(|_| format!("Invalid size \"{}\".", n))?;
						let tui = self.screen.as_mut().ok_or("The TUI is not active.")?;
						if words[0] == "width" {
							tui.widths.insert((*name).to_owned(), n);
						} else {
							tui.heights.insert((*name).to_owned(), n);
						}
						tui.layout_windows();
						tui.screen.force();
						tui.dirty = true;
						Ok(())
					}
					_ => Err("Usage: tui window width|height NAME N".into())
				}
			}
			"" => Err("Usage: tui enable|disable|new-layout|window".into()),
			other => Err(format!("Undefined tui command: \"{}\".", other).into())
		}
	}

	pub fn cmd_layout(&mut self, args: &str) -> Result<()> {
		let name = args.trim();
		if name.is_empty() {
			let names = self.tui_layout_names();
			self.say(&format!("Layouts: {}", names.join(", ")));
			return Ok(());
		}
		if self.screen.is_none() {
			if let Some(custom) = self.tui_custom.as_ref() {
				if !custom.iter().any(|(n, _)| n == name) && layout::builtin(name).is_none() && name != "next" && name != "prev" {
					return Err(format!("Unknown layout \"{}\".", name).into());
				}
			}
			self.tui_enable(None)?;
		}
		self.tui_switch(name).map_err(Into::into)
	}

	pub fn cmd_focus(&mut self, args: &str) -> Result<()> {
		let tui = self.screen.as_mut().ok_or("The TUI is not active.")?;
		match args.trim() {
			"next" | "" => tui.shift_focus(1),
			"prev" => tui.shift_focus(-1),
			name if tui.rect(name).is_some() && name != "status" => tui.focus = name.to_owned(),
			name => return Err(format!("No window \"{}\" in the current layout.", name).into())
		}
		tui.dirty = true;
		Ok(())
	}

	pub fn cmd_winheight(&mut self, args: &str) -> Result<()> {
		let tui = self.screen.as_mut().ok_or("The TUI is not active.")?;
		let (name, size) = args.trim().split_once(char::is_whitespace).ok_or("Usage: winheight WINDOW +N|-N|N")?;
		let rect = tui.rect(name).ok_or_else(|| format!("No window \"{}\" in the current layout.", name))?;
		let size = size.trim();
		let height = match size.chars().next() {
			Some('+') => rect.h.saturating_add(size[1..].parse().map_err(|_| "Invalid size.")?),
			Some('-') => rect.h.saturating_sub(size[1..].parse().map_err(|_| "Invalid size.")?),
			_ => size.parse().map_err(|_| "Invalid size.")?
		};
		tui.heights.insert(name.to_owned(), height.max(3));
		tui.layout_windows();
		tui.screen.force();
		tui.dirty = true;
		Ok(())
	}
}

fn window_move(tui: &mut Tui, name: &str, by: i64, height: i64) {
	match name {
		"src" => {
			let max = tui.source.lines.len().max(1) as i64;
			tui.source.cursor = (i64::from(tui.source.cursor) + by).clamp(1, max) as u32;
			let cursor = tui.source.cursor as usize;
			if cursor <= tui.source.top {
				tui.source.top = cursor - 1;
			} else if cursor > tui.source.top + height as usize {
				tui.source.top = cursor - height as usize;
			}
		}
		_ => scroll(tui, name, by)
	}
}

fn scroll(tui: &mut Tui, name: &str, by: i64) {
	let height = tui.rect(name).map_or(10, |r| r.h.saturating_sub(2) as usize);
	match name {
		"src" => {
			let max = tui.source.lines.len().saturating_sub(1) as i64;
			tui.source.top = (tui.source.top as i64 + by).clamp(0, max.max(0)) as usize;
		}
		"asm" => {
			let max = tui.asm.rows.len().saturating_sub(1) as i64;
			tui.asm.top = (tui.asm.top as i64 + by).clamp(0, max.max(0)) as usize;
		}
		"vars" => tui.vars_list.scroll(by, height),
		"stack" => tui.stack.scroll(by, height),
		"threads" => tui.threads.scroll(by, height),
		"breaks" => tui.breaks.scroll(by, height),
		"log" => tui.log_scroll = (tui.log_scroll as i64 - by).clamp(0, tui.logs.len() as i64) as usize,
		"cmd" => tui.command_scroll = (tui.command_scroll as i64 - by).clamp(0, tui.commands.len() as i64) as usize,
		_ => {}
	}
	tui.dirty = true;
}

#[allow(clippy::too_many_arguments)]
fn draw(tui: &mut Tui, name: &str, rect: Rect, border: Border, focused: bool, compact: bool, prompt: &str, styled: bool) {
	let running = tui.running;
	let dim_text = Style::PLAIN.dim();
	match name {
		"status" => {
			tui.screen.fill(rect, Style::PLAIN.reverse());
			let status = tui.status.clone();
			tui.screen.text(rect.x, rect.y, rect.w, &status, Style::PLAIN.reverse());
		}
		"cmd" => {
			let height = rect.h as usize;
			let (line, cursor) = match &tui.asking {
				Some(question) => tui.editor.prompt_line(question),
				None if tui.single_key => (
					format!("{}[single-key mode: c n s f i o u d w v p b, q to leave]", prompt),
					prompt.chars().count()
				),
				None => tui.editor.prompt_line(prompt)
			};
			let output = height.saturating_sub(1);
			let total = tui.commands.len();
			let end = total.saturating_sub(tui.command_scroll);
			let start = end.saturating_sub(output);
			let lines: Vec<String> = tui.commands.iter().skip(start).take(end - start).cloned().collect();
			for (i, text) in lines.iter().enumerate() {
				tui.screen.styled(rect.x, rect.y + i as u16, rect.w, text, Style::PLAIN);
			}
			let y = rect.y + rect.h - 1;
			let width = rect.w as usize;
			let skip = cursor.saturating_sub(width.saturating_sub(1));
			let shown: String = line.chars().skip(skip).collect();
			tui.screen.text(rect.x, y, rect.w, &shown, Style::PLAIN);
			tui.screen.cursor = Some((rect.x + (cursor - skip) as u16, y));
		}
		"src" => {
			let title = match (&tui.source.file, running) {
				(Some(file), true) => format!("{} (running)", file),
				(Some(file), false) => file.clone(),
				(None, _) => "src".to_owned()
			};
			tui.screen.frame(rect, &title, border, focused, running);
			let inner = rect.inner();
			if tui.source.file.is_none() {
				tui.screen.text(
					inner.x + 1,
					inner.y,
					inner.w,
					"No source: the world is running, or the frame has no line information.",
					dim_text
				);
				return;
			}
			let width = if compact { 4 } else { 5 };
			for row in 0..inner.h as usize {
				let number = tui.source.top + row + 1;
				let Some(text) = tui.source.lines.get(number - 1).cloned() else { break };
				let line = number as u32;
				let current = tui.source.current == Some(line);
				let mark = tui.source.marks.get(&line).copied();
				let (first, second) = match (current, mark) {
					(true, _) => (
						mark.map_or(' ', |m| {
							if m.3 {
								'D'
							} else if m.0 {
								'B'
							} else {
								'b'
							}
						}),
						'>'
					),
					(false, Some((hit, enabled, conditional, log))) => (
						if log {
							'D'
						} else if hit {
							'B'
						} else {
							'b'
						},
						if conditional {
							'?'
						} else if enabled {
							'+'
						} else {
							'-'
						}
					),
					(false, None) => (' ', ' ')
				};
				let has_code = tui.source.code.contains(&line) || tui.source.code.is_empty();
				let mut style = if has_code { Style::PLAIN } else { dim_text };
				if current {
					style = style.bold().reverse();
				}
				if focused && tui.source.cursor == line && !current {
					style = style.reverse();
				}
				let y = inner.y + row as u16;
				let margin = format!("{}{}{:>width$} ", first, second, number, width = width);
				let margin_style = if mark.is_some() { Style::fg(Color::Red).bold() } else { dim_text };
				let used = tui.screen.text(inner.x, y, inner.w, &margin, margin_style);
				tui.screen.styled(inner.x + used, y, inner.w.saturating_sub(used), &text, style);
			}
		}
		"asm" => {
			tui.screen
				.frame(rect, if running { "asm (running)" } else { "asm" }, border, focused, running);
			let inner = rect.inner();
			let rows: Vec<String> = tui.asm.rows.iter().skip(tui.asm.top).take(inner.h as usize).cloned().collect();
			for (i, text) in rows.iter().enumerate() {
				let current = tui.asm_current == Some(tui.asm.top + i);
				let style = if current { Style::PLAIN.bold().reverse() } else { Style::PLAIN };
				tui.screen.styled(inner.x, inner.y + i as u16, inner.w, text, style);
			}
		}
		"vars" => {
			let title = if running {
				"vars — world running, values as of last stop"
			} else {
				"vars"
			};
			tui.screen.frame(rect, title, border, focused, running);
			let inner = rect.inner();
			let height = inner.h as usize;
			if tui.vars_list.selected < tui.vars_list.top {
				tui.vars_list.top = tui.vars_list.selected;
			}
			if height > 0 && tui.vars_list.selected >= tui.vars_list.top + height {
				tui.vars_list.top = tui.vars_list.selected + 1 - height;
			}
			let rows: Vec<(usize, VarRow)> = tui.vars.iter().cloned().enumerate().skip(tui.vars_list.top).take(height).collect();
			for (i, (at, row)) in rows.iter().enumerate() {
				let indent = "  ".repeat(row.depth);
				let arrow = if row.group || row.expanded {
					"▾ "
				} else if row.expandable {
					"▸ "
				} else {
					"  "
				};
				let arrow = if border == Border::Ascii {
					if row.group || row.expanded {
						"v "
					} else if row.expandable {
						"> "
					} else {
						"  "
					}
				} else {
					arrow
				};
				let text = if row.group {
					format!("{}{}{}", indent, arrow, row.label)
				} else {
					format!("{}{}{} = {}{}", indent, arrow, row.label, row.text, if row.changed { " *" } else { "" })
				};
				let mut style = if running {
					dim_text
				} else if row.changed {
					Style::fg(Color::Yellow).bold()
				} else {
					Style::PLAIN
				};
				if row.group {
					style = style.bold();
				}
				if focused && *at == tui.vars_list.selected {
					style = style.reverse();
				}
				tui.screen.text(inner.x, inner.y + i as u16, inner.w, &text, style);
			}
		}
		"stack" | "threads" | "breaks" => {
			let title = match (name, running) {
				("stack", true) => "stack — world running",
				("threads", true) => "threads — world running",
				(name, _) => name
			};
			tui.screen.frame(rect, title, border, focused, running && name != "breaks");
			let inner = rect.inner();
			let height = inner.h as usize;
			let list = match name {
				"stack" => &mut tui.stack,
				"threads" => &mut tui.threads,
				_ => &mut tui.breaks
			};
			if list.selected < list.top {
				list.top = list.selected;
			}
			if height > 0 && list.selected >= list.top + height {
				list.top = list.selected + 1 - height;
			}
			let rows: Vec<(usize, String)> = list.rows.iter().cloned().enumerate().skip(list.top).take(height).collect();
			let selected = list.selected;
			for (i, (at, text)) in rows.iter().enumerate() {
				let marker = if name == "stack" && *at == selected { "> " } else { "  " };
				let mut style = if running && name != "breaks" { dim_text } else { Style::PLAIN };
				if focused && *at == selected {
					style = style.reverse();
				}
				tui.screen
					.text(inner.x, inner.y + i as u16, inner.w, &format!("{}{}", marker, text), style);
			}
			if rows.is_empty() {
				let empty = if name == "breaks" {
					"No breakpoints."
				} else {
					"Nothing to show while the world runs."
				};
				tui.screen.text(inner.x + 1, inner.y, inner.w, empty, dim_text);
			}
		}
		"log" => {
			tui.screen.frame(rect, "log", border, focused, false);
			let inner = rect.inner();
			let height = inner.h as usize;
			let end = tui.logs.len().saturating_sub(tui.log_scroll);
			let start = end.saturating_sub(height);
			let lines: Vec<String> = tui.logs.iter().skip(start).take(end - start).cloned().collect();
			for (i, text) in lines.iter().enumerate() {
				let text = if styled { text.clone() } else { super::strip_ansi(text) };
				tui.screen.styled(inner.x, inner.y + i as u16, inner.w, &text, Style::PLAIN);
			}
		}
		_ => {}
	}
}
