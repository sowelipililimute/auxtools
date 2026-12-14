macro_rules! say_part {
	($($arg:tt)*) => {
		crate::cli::say(format_args!($($arg)*))
	};
}

macro_rules! say {
	($($arg:tt)*) => {
		crate::cli::say(format_args!("{}\n", format_args!($($arg)*)))
	};
}

mod args;
mod check;
mod help;
mod hold;
mod json;
mod launch;
mod log;
mod profile;
mod repl;
mod stop;
mod trace;

use std::{
	io,
	path::Path,
	time::{Duration, Instant}
};

use auxtools_cli::{
	client::{
		ops::{Asks, Operations, Placed, Trigger, Unplaced},
		Client, Heard, Lost
	},
	local
};
use auxtools_protocol::*;
use serde_json::{json, Map, Value};

use self::args::{Command, WaitFor};
use crate::adapter::files::WorldFiles;

pub struct Failure(pub i32, pub String);

impl From<io::Error> for Failure {
	fn from(e: io::Error) -> Self {
		Self(1, e.to_string())
	}
}

impl From<String> for Failure {
	fn from(message: String) -> Self {
		Self(1, message)
	}
}

impl From<&str> for Failure {
	fn from(message: &str) -> Self {
		Self(1, message.to_owned())
	}
}

pub type Result<T> = std::result::Result<T, Failure>;

const TIMED_OUT: i32 = 2;
const HUNG_UP: i32 = 3;

pub fn run(args: &[String]) -> ! {
	#[cfg(unix)]
	unsafe {
		libc::signal(libc::SIGPIPE, libc::SIG_DFL);
	}
	let code = match execute(args) {
		Ok(()) => 0,
		Err(Failure(code, message)) => {
			if !message.is_empty() {
				eprintln!("error: {}", message);
			}
			code
		}
	};
	std::process::exit(code)
}

thread_local! {
	static SAID: std::cell::RefCell<Option<Box<dyn FnMut(&str)>>> = std::cell::RefCell::new(None);
}

pub fn said_to(hook: Option<Box<dyn FnMut(&str)>>) -> Option<Box<dyn FnMut(&str)>> {
	SAID.with(|said| std::mem::replace(&mut *said.borrow_mut(), hook))
}

pub fn say(text: std::fmt::Arguments) {
	use std::io::Write;
	let hooked = SAID.with(|said| match said.borrow_mut().as_mut() {
		Some(hook) => {
			hook(&text.to_string());
			true
		}
		None => false
	});
	if hooked {
		return;
	}
	let mut stdout = io::stdout().lock();
	if stdout.write_fmt(text).and_then(|()| stdout.flush()).is_err() {
		std::process::exit(0);
	}
}

fn execute(raw: &[String]) -> Result<()> {
	let cli = match args::parse(raw) {
		Ok(cli) => cli,
		Err(args::Unparsed::Help(page)) => {
			say_part!("{}", page);
			return Ok(());
		}
		Err(args::Unparsed::Usage(why)) => return Err(why.into())
	};
	let Some(command) = cli.command else {
		if cli.version {
			return version(false);
		}
		return help::show(&[]);
	};
	if cli.pid.is_some() && !command.selects_world() {
		return Err(format!("--pid cannot be used with '{}'", command.name()).into());
	}
	if cli.response_timeout.is_some() && !command.awaits_responses() {
		return Err(match command {
			Command::Stop(_) => "--response-timeout cannot be used with 'stop'. Use --timeout to set the shutdown timeout.".to_owned(),
			_ => format!("--response-timeout cannot be used with '{}'", command.name())
		}
		.into());
	}
	args::rules(&command)?;
	match command {
		Command::Dap => {
			crate::adapter::run();
			Ok(())
		}
		Command::Help(help) => help::show(&help.path),
		Command::Version(version) => self::version(version.json),
		Command::List(list) => self::list(list.json),
		Command::Launch(launch) => launch::launch(&launch, raw.iter().any(|arg| arg == "--")),
		Command::Repl(args) => repl::run(&args, cli.pid, cli.response_timeout, raw.iter().any(|arg| arg == "--")),
		Command::Check(check) => check::check(&check),
		Command::Wait(args::Wait { event: None }) => {
			help::show(&["wait".to_owned()])?;
			Err("wait requires a command: pause, reload, or reboot".into())
		}
		command => {
			let hold_max = hold::max(&command)?;
			let pid = match cli.pid {
				Some(pid) => pid,
				None => only_world()?
			};
			let mut world = World::connect(pid)?;
			world.patience = cli.response_timeout.unwrap_or(args::DEFAULT_RESPONSE_TIMEOUT);
			if let Some(limit) = hold_max {
				world.hold_max(limit)?;
			}
			let result = world.command(command);
			world.leave();
			result
		}
	}
}

fn version(as_json: bool) -> Result<()> {
	if as_json {
		say!("{}", json!({ "version": env!("CARGO_PKG_VERSION"), "protocol": PROTOCOL_VERSION }));
	} else {
		say!("auxtools {} (protocol {})", env!("CARGO_PKG_VERSION"), PROTOCOL_VERSION);
	}
	Ok(())
}

fn list(as_json: bool) -> Result<()> {
	let worlds = local::worlds();
	if as_json {
		say!("{}", serde_json::to_string(&worlds).map_err(|e| e.to_string())?);
		return Ok(());
	}
	if worlds.is_empty() {
		say!("No worlds found with the debug library loaded.");
		return Ok(());
	}
	let mut rows = vec![["PID", "PROGRAM", "PROTOCOL", "COMPATIBLE", "RESPONSIVE", "DMB", "CWD", "ARGS"].map(str::to_owned)];
	for world in &worlds {
		let unknown = |text: String| if text.is_empty() { "-".to_owned() } else { text };
		rows.push([
			world.pid.to_string(),
			world.program.clone(),
			world.protocol.to_string(),
			if world.compatible { "yes" } else { "no" }.to_owned(),
			match world.responsive {
				Some(true) => "yes",
				Some(false) => "no",
				None => "-"
			}
			.to_owned(),
			unknown(world.dmb.as_ref().map(|dmb| dmb.display().to_string()).unwrap_or_default()),
			unknown(world.cwd.clone()),
			unknown(world.args.join(" "))
		]);
	}
	for row in &rows {
		let mut line = String::new();
		for (column, cell) in row.iter().enumerate() {
			let width = rows.iter().map(|row| row[column].chars().count()).max().unwrap_or(0);
			line += &format!("{:width$}  ", cell);
		}
		say!("{}", line.trim_end());
	}
	for world in &worlds {
		if let Some(why) = &world.unavailable {
			say!("pid {}: debugger initialization failed: {}", world.pid, why);
		}
	}
	Ok(())
}

fn seconds_text(time: Duration) -> String {
	let seconds = time.as_secs_f64();
	let number = if seconds.fract() == 0.0 {
		format!("{}", seconds as u64)
	} else {
		format!("{}", seconds)
	};
	format!("{} {}", number, if seconds == 1.0 { "second" } else { "seconds" })
}

fn given_text(value: &str) -> Result<String> {
	match value.strip_prefix('@') {
		Some(rest) if rest.starts_with('@') => Ok(rest.to_owned()),
		Some(file) => read_text(file),
		None => Ok(value.to_owned())
	}
}

fn read_text(file: &str) -> Result<String> {
	let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {}", file, e))?;
	Ok(text.trim_end_matches(['\r', '\n']).to_owned())
}

fn read_stdin() -> Result<String> {
	use std::io::{IsTerminal, Read};
	if io::stdin().is_terminal() {
		return Err("cannot read expression from stdin: stdin is a terminal".into());
	}
	let mut text = String::new();
	io::stdin().read_to_string(&mut text).map_err(|e| format!("cannot read stdin: {}", e))?;
	Ok(text.trim_end_matches(['\r', '\n']).to_owned())
}

fn expression(words: &[String], file: Option<&Path>, stdin: impl FnOnce() -> Result<String>) -> Result<String> {
	let (expression, from) = match (words, file) {
		(_, Some(file)) => (read_text(&file.to_string_lossy())?, file.display().to_string()),
		([dash], None) if dash == "-" => (stdin()?, "stdin".to_owned()),
		(_, None) => return Ok(words.join(" "))
	};
	if expression.trim().is_empty() {
		return Err(format!("{} contains no expression", from).into());
	}
	Ok(expression)
}

enum Place<'a> {
	Proc(ProcRef),
	Line(&'a str, u32)
}

impl<'a> Place<'a> {
	fn of(text: &'a str) -> Result<Self> {
		let line = text.rsplit_once(':').and_then(|(file, line)| Some((file, line.parse().ok()?)));
		match line {
			Some((file, line)) => Ok(Place::Line(file, line)),
			None if text.starts_with(['/', '(']) => proc_ref(text).map(Place::Proc),
			None => Err(format!("invalid location '{}': expected FILE:LINE or /proc/path[#N]", text).into())
		}
	}
}

fn proc_ref(text: &str) -> Result<ProcRef> {
	if !text.starts_with(['/', '(']) {
		return Err(format!("invalid proc path '{}': expected /PATH[#N]", text).into());
	}
	let (path, override_id) = match text.split_once('#') {
		Some((path, id)) => (
			path,
			id.parse()
				.map_err(|_| format!("invalid definition index '{}' in '{}': expected a non-negative integer", id, text))?
		),
		None => (text, 0)
	};
	Ok(ProcRef {
		path: path.to_owned(),
		override_id
	})
}

fn proc_name(proc: &ProcRef) -> String {
	match proc.override_id {
		0 => proc.path.clone(),
		n => format!("{}#{}", proc.path, n)
	}
}

const fn only_looks(command: &Command) -> bool {
	matches!(
		command,
		Command::Status(_) | Command::Log(_) | Command::Proc(_) | Command::Disassemble(_) | Command::Trace(_) | Command::Profile(_)
	)
}

fn cannot_connect(pid: u32, why: &io::Error) -> String {
	format!("cannot connect to process {}: {}", pid, why)
}

fn only_world() -> Result<u32> {
	let worlds = local::worlds();
	let compatible: Vec<&local::World> = worlds.iter().filter(|world| world.compatible).collect();
	match compatible.as_slice() {
		[world] => Ok(world.pid),
		[] if worlds.is_empty() => Err("no worlds found with the debug library loaded. Start one with 'auxtools launch'.".into()),
		[] => Err(format!(
			"no compatible worlds found. {} {} a different debug protocol (this CLI uses protocol {}). Run 'auxtools list' for details.",
			match worlds.len() {
				1 => "The running world".to_owned(),
				n => format!("The {} running worlds", n)
			},
			if worlds.len() == 1 { "uses" } else { "use" },
			PROTOCOL_VERSION
		)
		.into()),
		_ => Err("multiple compatible worlds found. Select one with --pid (run 'auxtools list' to see their PIDs).".into())
	}
}

struct Wait {
	breaks: Vec<String>,
	changes: Vec<String>,
	frame: u32,
	condition: Option<String>,
	runtimes: bool,
	caught: bool,
	runtime_filter: RuntimeFilter,
	timeout: Option<Duration>,
	hold: bool
}

enum Stepped {
	Paused(BreakpointReason),
	Ended,
	TimedOut
}

pub struct World {
	pid: u32,
	client: Client,
	events: Vec<Response>,
	notes: Vec<String>,
	failed_conditions: Vec<String>,
	show_instruction: bool,
	json: Option<u32>,
	waited: Map<String, Value>,
	patience: Duration,
	unavailable: Option<String>,
	breakpoints_set: u32,
	watcher: bool,
	answered_after: u64
}

impl World {
	fn connect(pid: u32) -> Result<Self> {
		let client = Client::open(pid).map_err(|e| cannot_connect(pid, &e))?;
		Ok(Self::with_client(pid, client))
	}

	fn with_client(pid: u32, client: Client) -> Self {
		Self {
			pid,
			client,
			events: vec![],
			notes: vec![],
			failed_conditions: vec![],
			show_instruction: false,
			json: None,
			waited: Map::new(),
			patience: args::DEFAULT_RESPONSE_TIMEOUT,
			unavailable: None,
			breakpoints_set: 0,
			watcher: false,
			answered_after: 0
		}
	}

	fn command(&mut self, command: Command) -> Result<()> {
		if only_looks(&command) {
			self.watch_only(None)?;
		}
		let output = |json: bool, depth: Option<u32>| json.then(|| depth.unwrap_or(json::DEFAULT_DEPTH));
		match command {
			Command::Status(args) => {
				self.json = output(args.json, None);
				self.status()
			}
			Command::Stop(args) => stop::stop(self, &args),
			Command::Reboot(args) => stop::reboot(self, &args),
			Command::Reconnect(args) => stop::reconnect(self, &args),
			Command::Log(args) => log::log(self, &args),
			Command::Stack(args) => {
				self.json = output(args.json, None);
				self.stack(args.all)
			}
			Command::Vars(args) => {
				self.json = output(args.json, args.depth);
				self.vars(args.frame.unwrap_or(0), args.globals)
			}
			Command::Eval(args) => {
				self.json = output(args.json, args.depth);
				let expression = expression(&args.expression, args.file.as_deref(), read_stdin)?;
				match &args.src {
					object if args.spawn => self.spawn(&expression, object.as_deref(), args.wait.then_some(args.timeout)),
					Some(object) => self.eval_on(object, &expression),
					None => self.eval(&expression, args.frame)
				}
			}
			Command::Proc(args) => {
				self.json = output(args.json, None);
				self.proc_info(&proc_ref(&args.proc)?)
			}
			Command::Disassemble(args) => {
				self.json = output(args.json, None);
				self.disassemble(&proc_ref(&args.proc)?)
			}
			Command::Pause(args) => {
				self.json = output(args.json, None);
				self.pause()
			}
			Command::Continue(args) => {
				self.json = output(args.json, None);
				self.resume()
			}
			Command::StepOver(args) => {
				self.json = output(args.json, None);
				self.show_instruction = args.instruction;
				let kind = match args.instruction {
					true => ContinueKind::StepOverInstruction { stack_id: 0 },
					false => ContinueKind::StepOver { stack_id: 0 }
				};
				self.step(kind, args.timeout)
			}
			Command::StepIn(args) => {
				self.json = output(args.json, None);
				self.show_instruction = args.instruction;
				let kind = match args.instruction {
					true => ContinueKind::StepIntoInstruction { stack_id: 0 },
					false => ContinueKind::StepInto { stack_id: 0 }
				};
				self.step(kind, args.timeout)
			}
			Command::StepOut(args) => {
				self.json = output(args.json, None);
				self.step(ContinueKind::StepOut { stack_id: 0 }, args.timeout)
			}
			Command::Wait(args::Wait {
				event: Some(WaitFor::Pause(args))
			}) => {
				self.json = output(args.json, None);
				self.wait(Wait {
					breaks: args.breaks,
					changes: args.changes.iter().map(|text| given_text(text)).collect::<Result<_>>()?,
					frame: args.frame.unwrap_or(0),
					condition: args.condition.as_deref().map(given_text).transpose()?,
					runtimes: args.runtimes || args.caught || args.runtime_filter.is_some(),
					caught: args.caught,
					runtime_filter: args.runtime_filter.as_deref().map(RuntimeFilter::parse).unwrap_or_default(),
					timeout: args.timeout,
					hold: !args.no_hold
				})
			}
			Command::Wait(args::Wait {
				event: Some(WaitFor::Reload(args))
			}) => log::wait_reload(self, args.since, args.timeout, args.json),
			Command::Wait(args::Wait {
				event: Some(WaitFor::Reboot(args))
			}) => log::wait_reboot(self, args.since, args.timeout, args.json),
			Command::Trace(args) => trace::trace(self, &args),
			Command::Profile(args) => profile::profile(self, &args),
			Command::Wait(args::Wait { event: None })
			| Command::Launch(_)
			| Command::Repl(_)
			| Command::List(_)
			| Command::Check(_)
			| Command::Dap
			| Command::Help(_)
			| Command::Version(_) => Ok(())
		}
	}

	fn aside(&self, text: &str) {
		if self.json.is_some() {
			eprintln!("{}", text);
		} else {
			say!("{}", text);
		}
	}

	fn leave(&mut self) {
		let _ = self.client.leave();
		self.client.close();
	}

	fn lost(&self, lost: Lost) -> Failure {
		match lost {
			Lost::Incompatible(theirs) => cannot_connect(self.pid, &local::incompatible(theirs)).into(),
			Lost::Unsent(_) | Lost::Closed => hung_up()
		}
	}

	fn send(&mut self, request: &Request, until: Option<Instant>) -> Result<Option<RequestId>> {
		self.client.ask(request, until).map_err(|lost| self.lost(lost))
	}

	fn tell(&mut self, request: &Request) -> Result<()> {
		match self.client.tell(request, Some(Instant::now() + self.patience)) {
			Ok(true) => Ok(()),
			Ok(false) => Err(self.unresponsive("respond")),
			Err(lost) => Err(self.lost(lost))
		}
	}

	fn next(&mut self, until: Option<Instant>) -> Result<Option<Response>> {
		Ok(self.hear(until)?.map(|(_, response)| response))
	}

	fn hear(&mut self, until: Option<Instant>) -> Result<Option<(Option<RequestId>, Response)>> {
		loop {
			let response = match self.client.hear(until).map_err(|lost| self.lost(lost))? {
				None => return Ok(None),
				Some(Heard::Answer { to, response, after }) => {
					self.answered_after = after;
					return Ok(Some((Some(to), response)));
				}
				Some(Heard::Event(response)) => response
			};
			match response {
				Response::Disconnect => return Err(hung_up()),
				Response::Unavailable { reason } => {
					let failure = Failure(
						1,
						format!(
							"debugger initialization failed for PID {}: {}. The world is still running. Run 'auxtools stop' to terminate it.",
							self.pid, reason
						)
					);
					self.unavailable = Some(reason);
					return Err(failure);
				}
				Response::Notification { message } => self.notes.push(message),
				Response::ShuttingDown => self.notes.push(WORLD_SHUTTING_DOWN.to_owned()),
				Response::CodeChanged => {}
				Response::ConditionFailed { message } => {
					eprintln!("{}", message);
					self.failed_conditions.push(message);
				}
				Response::WatchEnded { reason, .. } => self.aside(&format!("data breakpoint ended: {}", reason)),
				response => return Ok(Some((None, response)))
			}
		}
	}

	fn request(&mut self, request: Request) -> Result<Response> {
		self.ask(&request)
	}

	fn request_by(&mut self, request: &Request, until: Instant) -> Result<Option<Response>> {
		let Some(id) = self.send(request, Some(until))? else {
			return Ok(None);
		};
		loop {
			match self.hear(Some(until))? {
				None => {
					self.client.give_up(id);
					return Ok(None);
				}
				Some((Some(to), response)) if to == id => return Ok(Some(response)),
				Some((Some(_), _)) => {}
				Some((None, event @ (Response::BreakpointHit { .. } | Response::Resumed | Response::StepEnded | Response::Log { .. }))) => {
					self.events.push(event)
				}
				Some((None, _)) => {}
			}
		}
	}

	fn unresponsive(&self, act: &str) -> Failure {
		Failure(
			TIMED_OUT,
			format!(
				"timed out after {} waiting for the world to {}. Pass --response-timeout to wait longer.",
				seconds_text(self.patience),
				act
			)
		)
	}

	fn watch_only(&mut self, until: Option<Instant>) -> Result<bool> {
		let patience = Instant::now() + self.patience;
		let by = until.map_or(patience, |until| until.min(patience));
		match self.request_by(&Request::Watcher, by)? {
			Some(Response::Ack) => {
				self.watcher = true;
				Ok(true)
			}
			Some(other) => Err(unexpected(&other)),
			None if by < patience => Ok(false),
			None => Err(self.unresponsive("respond"))
		}
	}

	fn answered_until_now(&mut self) -> Result<()> {
		self.paused().map(drop)
	}

	fn paused(&mut self) -> Result<Option<BreakpointReason>> {
		match self.request(Request::Status)? {
			Response::Status { paused } => Ok(paused.map(|stop| stop.reason)),
			other => Err(unexpected(&other))
		}
	}

	fn status(&mut self) -> Result<()> {
		let reason = self.paused()?;
		let (mut document, mut lines) = self.execution(reason.as_ref())?;
		let (loaded, up, world_time_ds, loads, last_reload) = match self.request(Request::Uptime)? {
			Response::Uptime {
				loaded,
				up,
				world_time_ds,
				loads,
				last_reload,
				..
			} => (loaded, up, world_time_ds, loads, last_reload),
			other => return Err(unexpected(&other))
		};
		document.insert("uptime_ms".to_owned(), json!((up * 1000.0).round() as u64));
		document.insert("world_time".to_owned(), json!(world_time_ds));
		document.insert("loads".to_owned(), json!(loads));
		document.insert("last_reload".to_owned(), last_reload.as_ref().map_or(Value::Null, log::to_json));
		lines.push(format!(
			"uptime: {} (loaded at {}), world.time {}, world loads: {}",
			log::duration(up),
			log::clock(loaded),
			log::number(world_time_ds),
			loads
		));
		lines.push(match &last_reload {
			Some(entry) => format!("last reload: {}", log::block(entry)),
			None => "last reload: none".to_owned()
		});
		self.print(document, &lines);
		Ok(())
	}

	fn print(&self, document: Map<String, Value>, lines: &[String]) {
		if self.json.is_some() {
			say!("{}", Value::Object(document));
		} else {
			for line in lines {
				say!("{}", line);
			}
		}
	}

	fn frames(&mut self, stack_id: u32, count: Option<u32>) -> Result<Vec<StackFrame>> {
		match self.request(Request::StackFrames {
			stack_id,
			start_frame: None,
			count
		})? {
			Response::StackFrames { frames, .. } => Ok(frames),
			other => Err(unexpected(&other))
		}
	}

	fn execution(&mut self, reason: Option<&BreakpointReason>) -> Result<(Map<String, Value>, Vec<String>)> {
		let Some(reason) = reason else {
			return Ok((json::execution(self.pid, None), vec![format!("pid {}: running", self.pid)]));
		};
		let why = match reason {
			BreakpointReason::Breakpoint => "at a breakpoint".to_owned(),
			BreakpointReason::Step => "after a step".to_owned(),
			BreakpointReason::Pause => "by request".to_owned(),
			BreakpointReason::Runtime { message, caught: false } => format!("on a runtime error: {}", message),
			BreakpointReason::Runtime { message, caught: true } => format!("on a caught runtime error: {}", message),
			BreakpointReason::Data { changes } => {
				let changes: Vec<String> = changes
					.iter()
					.map(|change| format!("{} changed from {} to {}", change.name, short(&change.old), short(&change.new)))
					.collect();
				format!("after a change: {}", changes.join("; "))
			}
		};
		let frames = self.frames(0, Some(20))?;
		let instruction = match (self.show_instruction, frames.first()) {
			(true, Some(top)) => Some(self.instruction_of(top)?),
			_ => None
		};
		let mut lines = vec![format!("pid {}: paused {}", self.pid, why)];
		for (i, frame) in frames.iter().enumerate() {
			lines.push(format!("#{} {}", i, place(frame)));
			if let (0, Some((offset, text))) = (i, &instruction) {
				lines.push(format!("   instruction {}: {}", offset, text));
			}
		}
		Ok((json::execution(self.pid, Some((reason, &frames, instruction))), lines))
	}

	fn report(&mut self, reason: Option<&BreakpointReason>) -> Result<()> {
		let (mut document, lines) = self.execution(reason)?;
		document.extend(std::mem::take(&mut self.waited));
		self.print(document, &lines);
		Ok(())
	}

	fn instruction_of(&mut self, frame: &StackFrame) -> Result<(u32, String)> {
		let offset = frame.instruction.offset_words;
		let disassembly = self.instructions(frame.code)?;
		let text = disassembly
			.instructions
			.iter()
			.find(|instruction| u32::from(instruction.offset_words) == offset)
			.map(|instruction| instruction.text.clone())
			.filter(|text| !text.is_empty())
			.unwrap_or_else(|| "(not disassembled)".to_owned());
		Ok((offset, text))
	}

	fn print_stack(&mut self, stack_id: u32, count: Option<u32>) -> Result<()> {
		for (i, frame) in self.frames(stack_id, count)?.iter().enumerate() {
			say!("#{} {}", i, place(frame));
		}
		Ok(())
	}

	fn need_pause(&mut self) -> Result<()> {
		match self.paused()? {
			Some(_) => Ok(()),
			None => Err("the world is running. Pause it first with 'auxtools pause' or 'auxtools wait pause'.".into())
		}
	}

	fn stack(&mut self, all: bool) -> Result<()> {
		self.need_pause()?;
		let stacks = match self.request(Request::Stacks {
			sleeping: Some(if all { u32::MAX } else { 0 })
		})? {
			Response::Stacks { stacks, .. } => stacks,
			other => return Err(unexpected(&other))
		};
		if self.json.is_some() {
			let mut listed = vec![];
			for stack in stacks.iter().filter(|s| all || !s.sleeping) {
				let frames: Vec<_> = self.frames(stack.id, None)?.iter().map(json::frame).collect();
				listed.push(match all {
					true => json!({ "id": stack.id, "name": stack.name, "sleeping": stack.sleeping, "frames": frames }),
					false => Value::Array(frames)
				});
			}
			let document = match all {
				true => Value::Array(listed),
				false => listed.pop().unwrap_or_else(|| json!([]))
			};
			say!("{}", document);
			return Ok(());
		}
		for stack in stacks.iter().filter(|s| all || !s.sleeping) {
			if all {
				say!("stack {}: {}{}", stack.id, stack.name, if stack.sleeping { " (sleeping)" } else { "" });
			}
			self.print_stack(stack.id, None)?;
		}
		Ok(())
	}

	fn frame_id(&mut self, n: u32) -> Result<u32> {
		self.need_pause()?;
		let frames = self.frames(0, Some(n.saturating_add(1)))?;
		match frames.get(n as usize) {
			Some(frame) => Ok(frame.id),
			None => Err(format!("frame {} does not exist (stack depth is {}, with frame 0 innermost)", n, frames.len()).into())
		}
	}

	fn vars(&mut self, frame: u32, globals: bool) -> Result<()> {
		let frame_id = self.frame_id(frame)?;
		let Response::Scopes {
			arguments,
			locals,
			globals: global_vars
		} = self.request(Request::Scopes { frame_id })?
		else {
			return Err("the world did not report the frame's variables".into());
		};
		let mut scopes = vec![("arguments", arguments), ("locals", locals)];
		if globals {
			scopes.push(("globals", global_vars));
		}
		if let Some(depth) = self.json {
			let mut document = Map::new();
			for (name, vars) in scopes {
				let values = match vars {
					Some(vars) => {
						let depth = depth.saturating_sub(1);
						match self.request(Request::RenderVariables { vars, depth })? {
							Response::RenderVariables(values) => values?,
							other => return Err(unexpected(&other))
						}
					}
					None => vec![]
				};
				document.insert(name.to_owned(), json::named(&values));
			}
			say!("{}", Value::Object(document));
			return Ok(());
		}
		for (name, vars) in scopes {
			say!("{}:", name);
			let Some(vars) = vars else { continue };
			let listed = self.request(Request::Variables {
				vars,
				start: None,
				count: None
			})?;
			let Response::Variables { vars } = listed else {
				return Err(format!("the world did not list the {}", name).into());
			};
			for var in vars {
				say!("  {} = {}", var.name, short(&var.value));
			}
		}
		Ok(())
	}

	fn eval(&mut self, expression: &str, frame: Option<u32>) -> Result<()> {
		let frame_id = match frame {
			Some(n) => Some(self.frame_id(n)?),
			None => match self.paused()? {
				Some(_) => Some(self.frame_id(0)?),
				None => None
			}
		};
		self.notes.clear();
		if let Some(depth) = self.json {
			let result = match self.request(Request::Render {
				frame_id,
				expression: expression.to_owned(),
				depth
			})? {
				Response::Render(result) => result,
				other => return Err(unexpected(&other))
			};
			for note in std::mem::take(&mut self.notes) {
				eprintln!("{}", note);
			}
			say!("{}", json::value(&result?));
			return Ok(());
		}
		let result = match self.request(Request::Eval {
			frame_id,
			command: expression.to_owned(),
			ending: false
		})? {
			Response::Eval(result) => result.map_err(|error| error.message),
			other => return Err(unexpected(&other))
		};
		for note in std::mem::take(&mut self.notes) {
			eprintln!("{}", note);
		}
		say!("{}", result?.value);
		Ok(())
	}

	fn eval_on(&mut self, object: &str, expression: &str) -> Result<()> {
		self.notes.clear();
		let response = self.request(Request::EvalOn {
			object: object.to_owned(),
			expression: expression.to_owned(),
			depth: self.json
		})?;
		for note in std::mem::take(&mut self.notes) {
			eprintln!("{}", note);
		}
		match response {
			Response::Render(result) => say!("{}", json::value(&result?)),
			Response::Eval(result) => say!("{}", result.map_err(|error| error.message)?.value),
			other => return Err(unexpected(&other))
		}
		Ok(())
	}

	fn spawn(&mut self, expression: &str, object: Option<&str>, wait: Option<Option<Duration>>) -> Result<()> {
		let newest = match self.request(Request::Journal {
			after: u64::MAX,
			kinds: vec![],
			limit: Some(0),
			follow: false
		})? {
			Response::Journal { last, .. } => last,
			other => return Err(unexpected(&other))
		};
		self.notes.clear();
		let number = match self.request(Request::Spawn {
			expression: expression.to_owned(),
			object: object.map(str::to_owned)
		})? {
			Response::Spawned(number) => number,
			other => return Err(unexpected(&other))
		};
		for note in std::mem::take(&mut self.notes) {
			eprintln!("{}", note);
		}
		let number = number?;
		let Some(timeout) = wait else {
			match self.json {
				Some(_) => say!("{}", json!({ "spawn": number })),
				None => say!("spawn {}", number)
			}
			return Ok(());
		};
		if self.paused()?.is_some() {
			eprintln!("the world is paused, so spawn {} will run once execution resumes", number);
		}

		let until = timeout.map(|timeout| Instant::now() + timeout);
		let mut follower = log::Follower::new(newest, vec![JournalKind::Spawned, JournalKind::World, JournalKind::Runtime]);
		loop {
			let Some(entry) = follower.next(self, until)? else {
				return Err(Failure(
					TIMED_OUT,
					format!(
						"timed out after {} waiting for spawn {} to finish. The spawned code continues running.",
						seconds_text(timeout.unwrap_or_default()),
						number
					)
				));
			};
			match entry.event {
				JournalEvent::Spawned { spawn, result, .. } if spawn == number => {
					let value = result?;
					match self.json {
						Some(_) => say!("{}", json::value(&value.rendered)),
						None => say!("{}", value.text)
					}
					return Ok(());
				}
				JournalEvent::Loaded { .. } => return Err(Failure(HUNG_UP, format!("the world rebooted before spawn {} finished", number))),
				JournalEvent::Runtime {
					message,
					caught: false,
					stack,
					spawn: Some(spawn)
				} if spawn == number && stack.first().is_some_and(|frame| frame.proc != "/auxtools_spawn_stub") => {
					eprintln!("{}", log::callee_runtime(&message, &stack));
				}
				_ => {}
			}
		}
	}

	fn find_proc(&mut self, proc: &ProcRef) -> Result<ProcInfo> {
		match self.request(Request::ProcInfo { proc: proc.clone() })? {
			Response::ProcInfo(info) => Ok(info?),
			other => Err(unexpected(&other))
		}
	}

	fn proc_info(&mut self, proc: &ProcRef) -> Result<()> {
		let info = self.find_proc(proc)?;
		let reloaded = info.reloaded.map(|how| match how {
			Reloaded::Lines => "lines",
			Reloaded::Code => "code",
			Reloaded::Added => "added"
		});
		let document = json!({
			"proc": proc_name(&info.proc),
			"file": info.file,
			"line": info.line,
			"definitions": info.definitions,
			"reloaded": reloaded
		});
		let mut place = proc_name(&info.proc);
		match (&info.file, info.line) {
			(Some(file), Some(line)) => place += &format!("  {}:{}", file, line),
			(Some(file), None) => place += &format!("  {}", file),
			(None, Some(line)) => place += &format!("  line {}", line),
			(None, None) => {}
		}
		let lines = [
			place,
			format!("definitions: {}", info.definitions),
			format!("reloaded: {}", match info.reloaded {
				None => "no",
				Some(Reloaded::Lines) => "lines (line numbers updated)",
				Some(Reloaded::Code) => "code (bytecode replaced)",
				Some(Reloaded::Added) => "added (new proc)"
			})
		];
		self.print(document.as_object().cloned().unwrap_or_default(), &lines);
		Ok(())
	}

	fn instructions(&mut self, code: CodeRef) -> Result<Disassembly> {
		match self.request(Request::Disassemble { code })? {
			Response::Disassemble(disassembly) => Ok(disassembly?),
			other => Err(unexpected(&other))
		}
	}

	fn disassemble(&mut self, proc: &ProcRef) -> Result<()> {
		let info = self.find_proc(proc)?;
		let disassembly = self.instructions(info.code)?;
		let text = |instruction: &BytecodeInstruction| match (&instruction.text, &disassembly.error) {
			(text, _) if !text.is_empty() => text.clone(),
			(_, Some(error)) => format!("(not disassembled: {})", error),
			(_, None) => "(not disassembled)".to_owned()
		};
		if self.json.is_some() {
			let instructions: Vec<_> = disassembly
				.instructions
				.iter()
				.map(|instruction| json!({ "offset": instruction.offset_words, "text": text(instruction), "line": instruction.line }))
				.collect();
			let document = json!({
				"proc": proc_name(&disassembly.proc),
				"file": disassembly.file,
				"instructions": instructions
			});
			say!("{}", document);
			return Ok(());
		}
		match &disassembly.file {
			Some(file) => say!("{}  {}", proc_name(&disassembly.proc), file),
			None => say!("{}", proc_name(&disassembly.proc))
		}
		let mut line = None;
		for instruction in &disassembly.instructions {
			if instruction.line != line && instruction.line.is_some() {
				line = instruction.line;
				say!("line {}:", line.unwrap());
			}
			say!("{:>6}  {}", instruction.offset_words, text(instruction));
		}
		Ok(())
	}

	fn say_bound(&mut self, place: &str, bound: &Bound) {
		eprintln!("{}", bound.describe());
		if self.json.is_some() {
			let said = json!([{ "place": place, "proc": proc_name(&bound.at.proc), "file": bound.file, "line": bound.line }]);
			self.say_waited("breakpoints", said, None);
		}
	}

	fn say_waited(&mut self, key: &str, value: Value, text: Option<&str>) {
		if self.json.is_none() {
			if let Some(text) = text {
				say!("{}", text);
			}
			return;
		}
		match (self.waited.get_mut(key), value) {
			(Some(Value::Array(had)), Value::Array(more)) => had.extend(more),
			(_, value) => {
				self.waited.insert(key.to_owned(), value);
			}
		}
	}

	fn ack(&mut self, request: Request) -> Result<()> {
		match self.request(request)? {
			Response::Ack => Ok(()),
			other => Err(unexpected(&other))
		}
	}

	fn await_pause(&mut self, until: Option<Instant>, hold: bool) -> Result<Option<BreakpointReason>> {
		self.await_pause_for(until, hold, |_| true)
	}

	fn await_pause_for(&mut self, until: Option<Instant>, hold: bool, ours: impl Fn(&Stop) -> bool) -> Result<Option<BreakpointReason>> {
		let reason = loop {
			if let Some(i) = self.events.iter().position(|e| matches!(e, Response::BreakpointHit { .. })) {
				let Response::BreakpointHit(stop) = self.events.remove(i) else {
					unreachable!()
				};
				if !ours(&stop) {
					continue;
				}
				break stop.reason;
			}
			match self.next(until)? {
				None => return Ok(None),
				Some(event @ Response::BreakpointHit { .. }) => self.events.push(event),
				Some(_) => {}
			}
		};
		if hold {
			self.ack(Request::HoldPause)?;
		}
		Ok(Some(reason))
	}

	fn pause(&mut self) -> Result<()> {
		if let Some(reason) = self.paused()? {
			self.ack(Request::HoldPause)?;
			return self.report(Some(&reason));
		}
		self.ack(Request::Pause)?;
		let until = Instant::now() + self.patience;
		match self.await_pause(Some(until), true)? {
			Some(reason) => self.report(Some(&reason)),
			None => Err(self.unresponsive("pause"))
		}
	}

	fn resume(&mut self) -> Result<()> {
		if self.paused()?.is_none() {
			return Err("the world is not paused".into());
		}
		self.ack(Request::Continue {
			kind: ContinueKind::Continue
		})?;
		let document = json!({ "pid": self.pid, "resumed": true });
		self.print(document.as_object().cloned().unwrap_or_default(), &[format!("pid {}: resumed", self.pid)]);
		Ok(())
	}

	fn runtimes_in(&mut self, from: &str, after: u64) -> Result<()> {
		let Response::Journal { entries, .. } = self.request(Request::Journal {
			after,
			kinds: vec![JournalKind::Runtime],
			limit: None,
			follow: false
		})?
		else {
			return Ok(());
		};
		for entry in entries {
			if let JournalEvent::Runtime {
				message,
				caught: false,
				stack,
				..
			} = entry.event
			{
				if let Some(at) = stack.iter().position(|frame| frame.proc == from) {
					if at == 0 {
						eprintln!("{} ended with a runtime error during the step: {}", from, message);
					} else {
						eprintln!(
							"{}, called by {}, ended with a runtime error during the step: {}",
							stack[0].proc, from, message
						);
					}
				}
			}
		}
		Ok(())
	}

	fn step(&mut self, kind: ContinueKind, timeout: Option<Duration>) -> Result<()> {
		self.need_pause()?;
		let from = self.frames(0, Some(1))?.first().map(|frame| proc_name(&frame.instruction.proc));
		let newest = match self.request(Request::Journal {
			after: u64::MAX,
			kinds: vec![],
			limit: Some(0),
			follow: false
		})? {
			Response::Journal { last, .. } => last,
			other => return Err(unexpected(&other))
		};
		self.events.clear();
		self.ack(Request::Continue { kind })?;
		let until = timeout.map(|timeout| Instant::now() + timeout);
		let stepped = loop {
			if let Some(i) = self
				.events
				.iter()
				.position(|e| matches!(e, Response::BreakpointHit { .. } | Response::StepEnded))
			{
				match self.events.remove(i) {
					Response::BreakpointHit(stop) => break Stepped::Paused(stop.reason),
					_ => break Stepped::Ended
				}
			}
			match self.next(until)? {
				None => break Stepped::TimedOut,
				Some(event @ (Response::BreakpointHit { .. } | Response::StepEnded)) => self.events.push(event),
				Some(_) => {}
			}
		};
		if !matches!(stepped, Stepped::TimedOut | Stepped::Paused(BreakpointReason::Runtime { .. })) {
			if let Some(from) = from {
				self.runtimes_in(&from, newest)?;
			}
		}
		match stepped {
			Stepped::Paused(reason) => {
				self.ack(Request::HoldPause)?;
				self.report(Some(&reason))
			}
			Stepped::Ended => {
				eprintln!("step completed with the world running: no frame remained to pause in");
				self.report(None)
			}
			Stepped::TimedOut => {
				if let Some(reason) = self.observe(Duration::from_secs(2)) {
					self.report(reason.as_ref())?;
				}
				Err(Failure(
					TIMED_OUT,
					format!(
						"timed out after {} waiting for the step to complete",
						seconds_text(timeout.unwrap_or_default())
					)
				))
			}
		}
	}

	fn observe(&mut self, patience: Duration) -> Option<Option<BreakpointReason>> {
		match self.request_by(&Request::Status, Instant::now() + patience) {
			Ok(Some(Response::Status { paused })) => Some(paused.map(|stop| stop.reason)),
			_ => None
		}
	}

	fn wait(&mut self, wait: Wait) -> Result<()> {
		if self.json.is_some() {
			self.waited = json!({ "already": false, "breakpoints": [], "watching": [] })
				.as_object()
				.cloned()
				.unwrap_or_default();
		}
		let paused = self.paused()?;
		let condition = if wait.changes.is_empty() { wait.condition.clone() } else { None };
		let mut ours_breakpoints = vec![];
		let mut ours_watches = vec![];
		for place in &wait.breaks {
			for bound in self.set_breakpoint(place, condition.clone(), None)? {
				self.say_bound(place, &bound);
				ours_breakpoints.push(bound.id);
			}
		}
		if let (Some(reason), true) = (&paused, wait.changes.is_empty()) {
			if wait.hold {
				self.ack(Request::HoldPause)?;
			}
			self.say_waited("already", Value::Bool(true), Some("already paused"));
			return self.report(Some(reason));
		}
		let frame_id = match &paused {
			Some(_) => Some(self.frame_id(wait.frame)?),
			None => None
		};
		for expression in &wait.changes {
			let place = WatchPlace::Expression {
				frame_id,
				expression: expression.clone()
			};
			let trigger = Trigger {
				condition: wait.condition.clone(),
				hit: None
			};
			match self.watch(place, &trigger)? {
				Ok(watch) => {
					ours_watches.push(watch.id);
					let said = json!([{ "name": watch.name, "value": watch.value }]);
					self.say_waited("watching", said, Some(&format!("watching {}, now {}", watch.name, short(&watch.value))));
				}
				Err(why) => return Err(format!("cannot set data breakpoint on {}: {}", expression, why).into())
			}
		}
		if paused.is_some() {
			self.events.clear();
			self.ack(Request::Continue {
				kind: ContinueKind::Continue
			})?;
		}
		if wait.runtimes {
			let catch = Request::CatchRuntimes {
				uncaught: Some(wait.runtime_filter.clone()),
				caught: wait.caught.then(|| wait.runtime_filter.clone())
			};
			self.tell(&catch)?;
			self.answered_until_now()?;
			eprintln!("catching runtime errors");
		}
		let until = wait.timeout.map(|t| Instant::now() + t);
		let triggered = !wait.breaks.is_empty() || !wait.changes.is_empty() || wait.runtimes;
		let ours = |stop: &Stop| {
			!triggered
				|| match &stop.reason {
					BreakpointReason::Breakpoint => stop.paused_by.iter().any(|id| ours_breakpoints.contains(id)),
					BreakpointReason::Data { changes } => changes.iter().any(|change| ours_watches.contains(&change.id)),
					BreakpointReason::Runtime { caught, message } => wait.runtimes && (wait.caught || !caught) && wait.runtime_filter.takes(message),
					BreakpointReason::Step | BreakpointReason::Pause => false
				}
		};
		match self.await_pause_for(until, wait.hold, ours)? {
			Some(reason) => self.report(Some(&reason)),
			None => Err(Failure(
				TIMED_OUT,
				format!(
					"timed out after {} waiting for the world to pause",
					seconds_text(wait.timeout.unwrap_or_default())
				)
			))
		}
	}

	fn set_breakpoint(&mut self, place: &str, condition: Option<String>, log: Option<Vec<LogPart>>) -> Result<Vec<Bound>> {
		let (instructions, asked_line) = match Place::of(place)? {
			Place::Proc(proc) => {
				let proc = self
					.find_proc(&proc)
					.map_err(|Failure(code, why)| Failure(code, format!("cannot set breakpoint at {}: {}", place, why)))?;
				(
					vec![InstructionRef {
						proc: proc.proc,
						offset_words: 0
					}],
					None
				)
			}
			Place::Line(file, line) => {
				let named = self.name_in_world(file, place)?;
				let instructions = self.locate(&named, line)?;
				if instructions.is_empty() {
					return Err(self.nowhere(file, &named, line)?);
				}
				(instructions, Some(line))
			}
		};
		let trigger = Trigger { condition, hit: None };
		let mut bound = vec![];
		for instruction in instructions {
			self.breakpoints_set += 1;
			let id = self.breakpoints_set;
			match self.place_breakpoint(id, &instruction, &trigger, log.clone(), false)? {
				Placed::Set { at, file, line } => bound.push(Bound {
					place: place.to_owned(),
					id,
					at,
					file,
					line,
					asked_line
				}),
				Placed::Refused(reason) => return Err(format!("cannot set breakpoint at {}: {}", place, reason).into()),
				Placed::Nowhere => return Err(format!("cannot set breakpoint at {}: proc not found or could not be hooked", place).into())
			}
		}
		Ok(bound)
	}

	fn unset_breakpoint(&mut self, bound: &Bound) -> Result<u32> {
		self.remove_breakpoint(bound.id)
	}

	fn name_in_world(&mut self, file: &str, place: &str) -> Result<String> {
		let dme = match self.request(Request::WorldInfo)? {
			Response::WorldInfo { args, cwd, .. } => {
				local::world_dmb(&args, &cwd).and_then(|dmb| std::path::absolute(dmb.with_extension("dme")).ok())
			}
			_ => None
		};
		WorldFiles::new(dme)
			.name(file)
			.map_err(|shared| format!("cannot set breakpoint at {}: {}. {}", place, shared, crate::adapter::SHARED_REMEDY).into())
	}

	fn nowhere(&mut self, file: &str, named: &str, line: u32) -> Result<Failure> {
		let lines = match self.unplaced(named) {
			Unplaced::NoLines => return Ok(format!("cannot set breakpoint at {}:{}: {}.", file, line, crate::adapter::NO_LINES).into()),
			Unplaced::Ambiguous(files) => {
				return Ok(format!(
					"cannot set breakpoint at {}:{}: {}. Specify one of those file names instead.",
					file,
					line,
					crate::adapter::ambiguous_text(named, &files)
				)
				.into())
			}
			Unplaced::NoCode => match self.request(Request::LinesWithCode {
				file: named.to_owned(),
				start: 0,
				end: u32::MAX
			})? {
				Response::LinesWithCode { lines } => lines,
				other => return Err(unexpected(&other))
			}
		};
		Ok(match lines.last() {
			None => format!("cannot set breakpoint at {}:{}: the world has no code from {}", file, line, file),
			Some(last) => format!("cannot set breakpoint at {}:{}: {} has no code after line {}", file, line, file, last)
		}
		.into())
	}
}

impl Asks for World {
	type Error = Failure;

	fn ask(&mut self, request: &Request) -> Result<Response> {
		let until = Instant::now() + self.patience;
		self.request_by(request, until)?.ok_or_else(|| self.unresponsive("respond"))
	}

	fn unexpected(response: &Response) -> Failure {
		unexpected(response)
	}
}

struct Bound {
	place: String,
	id: u32,
	at: InstructionRef,
	file: Option<String>,
	line: Option<u32>,
	asked_line: Option<u32>
}

impl Bound {
	fn spot(&self) -> String {
		spot(&self.at.proc, false, self.file.as_deref(), self.line)
	}

	fn describe(&self) -> String {
		let mut text = format!("breakpoint set at {}", self.spot());
		if let (Some(asked), Some(line)) = (self.asked_line, self.line) {
			if asked != line {
				text += &format!(" (moved from line {})", asked);
			}
		}
		if self.at.proc.path == GLOBAL_INIT {
			text += " (runs only at world startup to initialize global or static variables)";
		}
		text
	}
}

fn place(frame: &StackFrame) -> String {
	spot(&frame.instruction.proc, frame.old_code, frame.file.as_deref(), frame.line)
}

fn spot(proc: &ProcRef, old_code: bool, file: Option<&str>, line: Option<u32>) -> String {
	let name = match proc.override_id {
		0 => proc.path.clone(),
		n => format!("{}#{}", proc.path, n)
	};
	let name = if old_code { format!("{} (old code)", name) } else { name };
	match (file, line) {
		(Some(file), Some(line)) => format!("{}  {}:{}", name, file, line),
		(None, Some(line)) => format!("{}  line {}", name, line),
		(Some(file), None) => format!("{}  {}", name, file),
		(None, None) => name
	}
}

fn hung_up() -> Failure {
	Failure(HUNG_UP, "world connection ended before the operation completed".to_owned())
}

fn unexpected(response: &Response) -> Failure {
	match response {
		Response::EvalBusy { message } => Failure(1, message.clone()),
		_ => Failure(1, format!("unexpected response from the world: {:?}", response))
	}
}

const SHORT_VALUE: usize = 200;

fn short(value: &str) -> std::borrow::Cow<'_, str> {
	let length = value.chars().count();
	if length <= SHORT_VALUE + 50 {
		return value.into();
	}
	let start: String = value.chars().take(SHORT_VALUE).collect();
	format!("{}... ({} characters)", start, length).into()
}

#[cfg(test)]
mod tests {
	use std::time::Duration;

	#[test]
	fn long_values_are_cut_short() {
		assert_eq!(super::short("\"short\""), "\"short\"");
		let long = format!("\"{}\"", "0123456789".repeat(100));
		let shown = super::short(&long);
		assert!(shown.starts_with("\"0123456789") && shown.ends_with("... (1002 characters)"), "{}", shown);
		assert_eq!(shown.chars().count(), 200 + "... (1002 characters)".len());
	}

	use super::{expression, given_text, proc_ref, seconds_text, Failure, Place};

	fn args(args: &[&str]) -> Vec<String> {
		args.iter().map(|arg| (*arg).to_owned()).collect()
	}

	struct Scratch(std::path::PathBuf);

	impl Scratch {
		fn new(name: &str, text: &str) -> Self {
			let path = std::env::temp_dir().join(format!("auxtools-cli-{}-{}", std::process::id(), name));
			std::fs::write(&path, text).unwrap();
			Self(path)
		}

		fn path(&self) -> &str {
			self.0.to_str().unwrap()
		}
	}

	impl Drop for Scratch {
		fn drop(&mut self) {
			let _ = std::fs::remove_file(&self.0);
		}
	}

	#[test]
	fn an_option_reads_its_text_from_a_file_after_an_at() {
		let file = Scratch::new("given", "\"a b\" == /datum/x\r\n");
		assert_eq!(given_text("x > 1").ok().unwrap(), "x > 1");
		assert_eq!(given_text(&format!("@{}", file.path())).ok().unwrap(), "\"a b\" == /datum/x");
		assert_eq!(given_text("@@home").ok().unwrap(), "@home");
		let Err(Failure(1, why)) = given_text("@/no/such/file") else {
			panic!("a file that isn't there was read");
		};
		assert!(why.starts_with("cannot read /no/such/file: "), "{}", why);
	}

	#[test]
	fn evals_expression_is_its_words_a_file_or_stdin() {
		let none = || -> super::Result<String> { panic!("stdin was read") };
		assert_eq!(expression(&args(&["6", "*", "7"]), None, none).ok().unwrap(), "6 * 7");
		let file = Scratch::new("expression", "list(1, \"two\")\n\n");
		assert_eq!(expression(&[], Some(file.0.as_path()), none).ok().unwrap(), "list(1, \"two\")");
		assert_eq!(expression(&args(&["-"]), None, || Ok("1 + 1".to_owned())).ok().unwrap(), "1 + 1");
		assert_eq!(expression(&args(&["-", "1"]), None, none).ok().unwrap(), "- 1");
		let Err(Failure(1, why)) = expression(&args(&["-"]), None, || Ok("\n".to_owned())) else {
			panic!("nothing was an expression");
		};
		assert_eq!(why, "stdin contains no expression");
	}

	#[test]
	fn a_proc_is_its_path_and_which_definition() {
		let proc = proc_ref("/mob/proc/attack#2").ok().unwrap();
		assert_eq!((proc.path.as_str(), proc.override_id), ("/mob/proc/attack", 2));
		let proc = proc_ref("/value").ok().unwrap();
		assert_eq!((proc.path.as_str(), proc.override_id), ("/value", 0));
		let proc = proc_ref("(in list)#3").ok().unwrap();
		assert_eq!((proc.path.as_str(), proc.override_id), ("(in list)", 3));
		for wrong in ["value", "/value#", "/value#two", "#1"] {
			assert!(proc_ref(wrong).is_err(), "{}", wrong);
		}
	}

	#[test]
	fn a_place_ending_in_a_line_number_is_a_file() {
		let line = |text| match Place::of(text) {
			Ok(Place::Line(file, line)) => Some((file, line)),
			_ => None
		};
		let proc = |text| match Place::of(text) {
			Ok(Place::Proc(proc)) => Some((proc.path, proc.override_id)),
			_ => None
		};
		assert_eq!(line("code/map.dm:12"), Some(("code/map.dm", 12)));
		assert_eq!(line("/home/me/world/code/map.dm:12"), Some(("/home/me/world/code/map.dm", 12)));
		assert_eq!(line("C:\\world\\code\\map.dm:12"), Some(("C:\\world\\code\\map.dm", 12)));
		assert_eq!(proc("/mob/proc/attack#2"), Some(("/mob/proc/attack".to_owned(), 2)));
		assert_eq!(proc("/datum/proc/operator:="), Some(("/datum/proc/operator:=".to_owned(), 0)));
		assert_eq!(proc("(in list)#3"), Some(("(in list)".to_owned(), 3)));
		for wrong in ["code/map.dm", "code/map.dm:", "code/map.dm:twelve", "map"] {
			assert!(Place::of(wrong).is_err(), "{}", wrong);
		}
	}

	#[test]
	fn a_time_is_said_in_seconds() {
		assert_eq!(seconds_text(Duration::from_secs(30)), "30 seconds");
		assert_eq!(seconds_text(Duration::from_secs(1)), "1 second");
		assert_eq!(seconds_text(Duration::from_millis(500)), "0.5 seconds");
		assert_eq!(seconds_text(Duration::ZERO), "0 seconds");
	}

	#[test]
	fn eval_busy_translates_to_a_plain_cli_error() {
		let failure = super::unexpected(&auxtools_protocol::Response::EvalBusy {
			message: "another client is inspecting an evaluation runtime error".to_owned()
		});
		assert_eq!(failure.0, 1);
		assert_eq!(failure.1, "another client is inspecting an evaluation runtime error");
	}
}
